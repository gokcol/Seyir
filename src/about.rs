//! The same About dialog is available from Settings and both platform menus.
use super::{
    SettingsTab, Viewer,
    panel_ui::{self, Glyph},
    whats_new,
};
use crate::{i18n::tr, theme};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::updates::{BUILD, VERSION};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Page {
    Overview,
    News,
    #[cfg(not(mac_app_store))]
    Updates,
}

fn version() -> String {
    version_with(tr)
}

fn version_with(tr: fn(&str) -> &str) -> String {
    let mut label = format!("{} {VERSION} · {} {BUILD}", tr("Version"), tr("Build"));
    if cfg!(feature = "preview") {
        let number = option_env!("SEYIR_PREVIEW_NUMBER").unwrap_or("");
        label.push_str(format!(" · {} {number}", tr("Preview")).trim_end());
    }
    label
}

// Draw the ridges as strips so the horizon stays smooth at any display scale.
fn landscape(ui: &Ui, rect: Rect) {
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let dark = ui.visuals().dark_mode;
    let at = |x: f32, y: f32| rect.min + vec2(rect.width() * x, rect.height() * y);
    let rgb = Color32::from_rgb;
    let (sky, glow, lake, shore) = if dark {
        (
            rgb(30, 31, 82),
            rgb(196, 96, 142),
            rgb(24, 136, 164),
            rgb(11, 41, 65),
        )
    } else {
        (
            rgb(97, 93, 189),
            rgb(255, 167, 112),
            rgb(57, 181, 189),
            rgb(21, 69, 103),
        )
    };
    let strip = |top: &[(f32, f32)], base: f32, a, b| {
        let mut mesh = egui::Mesh::default();
        for (i, &(x, y)) in top.iter().enumerate() {
            mesh.colored_vertex(at(x, y), a);
            mesh.colored_vertex(at(x, base), b);
            let n = i as u32 * 2;
            if n != 0 {
                mesh.add_triangle(n - 2, n - 1, n);
                mesh.add_triangle(n - 1, n + 1, n);
            }
        }
        p.add(egui::Shape::mesh(mesh));
    };
    p.rect_filled(rect, 12, sky);
    strip(&[(0., 0.10), (1., 0.10)], 0.67, sky, glow);
    let gold = rgb(255, 231, 146);
    let sun = at(0.215, 0.46);
    for (radius, alpha) in [(42., 0.08), (31., 0.14), (22., 0.20), (16., 1.)] {
        p.circle_filled(sun, radius, gold.gamma_multiply(alpha));
    }
    for (x, y, r) in [
        (0.09, 0.25, 2.),
        (0.38, 0.31, 1.),
        (0.59, 0.19, 2.6),
        (0.75, 0.26, 1.6),
        (0.66, 0.36, 1.),
    ] {
        let pt = at(x, y);
        for axis in [Vec2::X, Vec2::Y] {
            p.line_segment([pt - axis * r, pt + axis * r], (1.2, Color32::WHITE));
        }
    }
    strip(
        &[
            (0., 0.41),
            (0.12, 0.56),
            (0.17, 0.53),
            (0.23, 0.61),
            (0.37, 0.41),
            (0.41, 0.45),
            (0.48, 0.34),
            (0.58, 0.53),
            (0.70, 0.39),
            (0.8, 0.55),
            (0.92, 0.38),
            (1., 0.46),
        ],
        0.68,
        sky.lerp_to_gamma(glow, 0.29),
        sky,
    );
    strip(
        &[
            (0., 0.52),
            (0.13, 0.61),
            (0.21, 0.66),
            (0.34, 0.54),
            (0.44, 0.61),
            (0.57, 0.48),
            (0.66, 0.56),
            (0.83, 0.36),
            (1., 0.57),
        ],
        0.7,
        rgb(49, 57, 126),
        shore,
    );
    p.rect_filled(Rect::from_min_max(at(0., 0.68), rect.max), 12, shore);
    strip(&[(0., 0.67), (1., 0.67)], 0.90, lake, shore);
    for (i, w) in [19., 12., 16., 8., 11., 5., 3.].into_iter().enumerate() {
        let y = 0.68 + i as f32 * 0.026;
        let mid = sun.x + (i as f32 * 2.).sin() * 4.;
        p.hline(
            mid - w..=mid + w,
            at(0., y).y,
            (1.6, gold.gamma_multiply(1. - i as f32 * 0.12)),
        );
    }
    // Near shore and the two small stands of pines.
    for side in [0., 1.] {
        let point = |x, y| at(if side == 0. { x } else { 1. - x }, y);
        let bank = if side == 0. { 0.12 } else { 0.29 };
        p.add(egui::Shape::convex_polygon(
            vec![point(0., 0.61), point(bank, 0.78), point(0., 0.82)],
            shore,
            Stroke::NONE,
        ));
        for (i, h) in [17., 26., 12., 19., 10.].into_iter().enumerate() {
            let x = 0.012 + i as f32 * bank * 0.12;
            let foot = point(x, 0.66 + 0.16 * x / bank);
            p.add(egui::Shape::convex_polygon(
                vec![foot - vec2(5., 0.), foot - vec2(0., h), foot + vec2(5., 0.)],
                shore,
                Stroke::NONE,
            ));
        }
    }
}

fn version_button(ui: &mut Ui) {
    let version = version();
    let os = if cfg!(windows) { "Windows" } else { "macOS" };
    // The clipboard needs logical Unicode order even in a right-to-left UI.
    let info = format!(
        "Seyir {} · {os} · {}",
        version_with(crate::i18n::native),
        std::env::consts::ARCH
    );
    let id = ui.id().with("copy-version");
    let now = ui.input(|i| i.time);
    let copied = ui
        .data(|d| d.get_temp::<f64>(id))
        .is_some_and(|until| now < until);
    let ink = if ui.visuals().dark_mode {
        Color32::from_rgb(126, 227, 215)
    } else {
        Color32::from_rgb(0, 103, 107)
    };
    let button = egui::Button::new((
        RichText::new(if copied { tr("Copied") } else { &version })
            .strong()
            .color(ink)
            .size(13.),
        egui::Atom::custom(id, Vec2::splat(15.)),
    ))
    .fill(ui.visuals().window_fill().lerp_to_gamma(ink, 0.11))
    .stroke(Stroke::NONE)
    .corner_radius(15)
    .wrap()
    .min_size(vec2(106., if theme::touch(ui.ctx()) { 40. } else { 29. }))
    .atom_ui(ui);
    if let Some(rect) = button.rect(id) {
        panel_ui::glyph(
            ui,
            rect,
            if copied { Glyph::Check } else { Glyph::Copy },
            ink,
        );
    }
    button.response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} · {info}", tr("Copy version")),
        )
    });
    if button
        .response
        .on_hover_text(format!("{}\n{info}", tr("Copy version")))
        .clicked()
    {
        ui.ctx().copy_text(info);
        ui.data_mut(|d| d.insert_temp(id, now + 1.6));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(1600));
    }
}

// The row is one button, including its icon and both lines of text.
fn action_row(ui: &mut Ui, icon: Glyph, label: &str, detail: &str, external: bool) -> bool {
    let width = ui.available_width();
    let ink = ui.visuals().text_color();
    let accent = if ui.visuals().dark_mode {
        Color32::from_rgb(126, 227, 215)
    } else {
        Color32::from_rgb(0, 103, 107)
    };
    let line = |text: &str, size, color| {
        ui.painter().layout(
            tr(text).into(),
            egui::FontId::proportional(size),
            color,
            (width - 82.).max(50.),
        )
    };
    let title = line(label, 15., ink);
    let sub = line(detail, 12.5, ui.visuals().weak_text_color());
    let height = title.size().y + 3. + sub.size().y;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, (height + 14.).max(52.)), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} · {}", tr(label), tr(detail)),
        )
    });
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let painter = ui.painter();
    let base = ui.visuals().window_fill();
    painter.rect_filled(
        rect,
        10,
        base.lerp_to_gamma(
            accent,
            if response.hovered() || response.has_focus() {
                0.14
            } else {
                0.05
            },
        ),
    );
    if response.has_focus() {
        painter.rect_stroke(rect, 10, (1.5, accent), egui::StrokeKind::Inside);
    }
    let tile = Rect::from_center_size(rect.left_center() + vec2(25., 0.), Vec2::splat(32.));
    painter.rect_filled(tile, 9, base.lerp_to_gamma(accent, 0.15));
    panel_ui::glyph(ui, tile.shrink(6.), icon, accent);
    let top = rect.left_center() + vec2(51., -height * 0.5);
    let below = top + vec2(0., title.size().y + 3.);
    painter.galley(top, title, ink);
    painter.galley(below, sub, ink);
    panel_ui::glyph(
        ui,
        Rect::from_center_size(rect.right_center() - vec2(16., 0.), Vec2::splat(16.)),
        if external {
            Glyph::Reveal
        } else {
            Glyph::Chevron
        },
        accent,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl Viewer {
    pub(super) fn open_updates(&mut self, ctx: &egui::Context) {
        #[cfg(not(mac_app_store))]
        {
            self.shortcuts_open = false;
            self.about = Some(Page::Updates);
            self.updates.check.requested = true;
        }
        #[cfg(mac_app_store)]
        if !crate::updates::open_apple() {
            self.report(Err(tr("Unable to open Mac App Store.").to_owned()));
        }
        ctx.request_repaint();
    }

    fn feedback(&self, ui: &mut Ui) {
        let edition = self.updates.edition;
        if let Some((title, detail)) = edition.feedback()
            && action_row(ui, Glyph::Star(false), title, detail, true)
        {
            edition.open_feedback(ui.ctx());
        }
    }

    pub(super) fn show_about(&mut self, ctx: &egui::Context, page: Page) {
        let bounds = ctx.content_rect();
        let width = (bounds.width() - 46.).clamp(180., 400.);
        let response = egui::Modal::new(egui::Id::new(("about-seyir", page)))
            .frame(theme::floating(ctx).corner_radius(18).inner_margin(14))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(7., 6.);
                let start = ui.cursor().top();
                if page == Page::Overview {
                    let mut bg = ui.painter().clone();
                    // Paint a faint version of Seyir's landscape behind the identity.
                    let rect = ui.available_rect_before_wrap();
                    bg.set_clip_rect(rect.intersect(ui.clip_rect()));
                    let banner = Rect::from_min_size(rect.min, vec2(width, 96.));
                    landscape(ui, banner);
                    bg.rect_filled(banner, 12, ui.visuals().window_fill().gamma_multiply(0.88));
                    egui::Frame::new().inner_margin(8).show(ui, |ui| {
                        panel_ui::dialog_header(ui, |ui| {
                            ui.horizontal(|ui| {
                                if width >= 270. {
                                    ui.image((
                                        self.app_icon.id(),
                                        Vec2::splat(if width < 340. { 48. } else { 64. }),
                                    ));
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.;
                                    ui.label(RichText::new("Seyir").size(23.).strong());
                                    ui.label(tr("Photo viewing and editing"));
                                    version_button(ui);
                                });
                            });
                        });
                    });
                } else {
                    panel_ui::dialog_header(ui, |ui| {
                        if panel_ui::dialog_button(ui, Glyph::Previous, "Back", false).clicked() {
                            self.about = Some(Page::Overview);
                        }
                    });
                }
                let footer = if theme::touch(ctx) { 58. } else { 48. };
                let remaining =
                    (bounds.height() - 48. - (ui.cursor().top() - start) - footer).max(40.);
                egui::ScrollArea::vertical()
                    .id_salt(("information", page))
                    .max_height(remaining)
                    .min_scrolled_height(0.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match page {
                        Page::Overview => self.about_details(ui),
                        Page::News => {
                            if whats_new::card(ui, false) == whats_new::Action::Language {
                                self.settings_tab = SettingsTab::Interface;
                                self.settings_open = true;
                                ui.close();
                            }
                            whats_new::history(ui);
                            self.feedback(ui);
                        }
                        #[cfg(not(mac_app_store))]
                        Page::Updates => {
                            ui.heading(tr("Updates"));
                            ui.weak(format!("Seyir · {}", version()));
                            ui.separator();
                            self.updates.check.show(ui);
                        }
                    });
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(width, 0.),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if panel_ui::dialog_button(ui, Glyph::Check, "Close", true).clicked() {
                            ui.close();
                        }
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 0.),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.weak(tr(self.updates.edition.label()));
                            },
                        );
                    },
                );
            });
        if response.should_close() {
            self.about = None;
        }
    }

    fn about_details(&mut self, ui: &mut Ui) {
        if action_row(
            ui,
            Glyph::Enhance,
            "What’s New",
            "Highlights of this version",
            false,
        ) {
            self.about = Some(Page::News);
        }
        let edition = self.updates.edition;
        if action_row(
            ui,
            Glyph::Refresh,
            edition.check_label(),
            edition.check_detail(),
            cfg!(mac_app_store),
        ) {
            self.open_updates(ui.ctx());
        }
        self.feedback(ui);
        ui.horizontal_wrapped(|ui| {
            if ui.link(tr("Help & tutorials")).clicked() {
                self.shortcuts_open = true;
                ui.close();
            }
            ui.weak("·");
            #[cfg(mac_app_store)]
            if ui.link(tr("Privacy & Support")).clicked() && !crate::mac_store::open_support() {
                self.report(Err("gokcol@gmail.com".into()));
                ui.close();
            }
            #[cfg(not(mac_app_store))]
            {
                ui.hyperlink_to(tr("Support"), "https://github.com/gokcol/Seyir/issues");
                ui.weak("·");
                ui.hyperlink_to(
                    tr("Privacy"),
                    "https://github.com/gokcol/Seyir/blob/main/PRIVACY.md",
                );
            }
        });
        ui.small(tr("Image viewer by Orhan Gökçöl"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn about_copies_only_build_details_and_opens_the_selected_panel() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.file = Some("private.png".into());
        v.canvas.angle = 90.;
        let frame = |v: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(680., 420.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    if v.shortcuts_open {
                        v.show_shortcuts(ctx);
                    } else {
                        v.show_about(ctx, v.about.unwrap());
                    }
                },
            )
        };
        let click = |v: &mut Viewer, label: &str| {
            frame(v, vec![]);
            let out = frame(v, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            frame(v, vec![egui::Event::PointerMoved(pos)]);
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(v, vec![button(true)]);
            frame(v, vec![button(false)])
        };
        v.about = Some(Page::Overview);
        assert!(v.image_dialog_open());
        let out = click(&mut v, &version());
        assert!(out.platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s.contains(&version()) && s.contains(std::env::consts::ARCH) && !s.contains("private.png"))));
        assert_eq!(v.about, Some(Page::Overview));
        let copied = frame(&mut v, vec![]);
        assert!(
            copied
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==tr("Copied")))
        );
        click(&mut v, tr("What’s New"));
        assert_eq!(v.about, Some(Page::News));
        assert!(!v.settings_open);
        frame(&mut v, vec![]);
        let news = frame(&mut v, vec![]);
        let shows = |label: &str| {
            news.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==label))
        };
        assert!(shows(tr("What’s New")));
        assert!(shows(&format!("SEYIR   /   {VERSION}")));
        assert!(
            !news
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::OpenUrl(_)))
        );
        #[cfg(not(mac_app_store))]
        assert!(!v.updates.check.requested);
        click(&mut v, tr("Back"));
        assert_eq!(v.about, Some(Page::Overview));
        #[cfg(not(mac_app_store))]
        {
            click(&mut v, tr("Check for Updates…"));
            assert_eq!(v.about, Some(Page::Updates));
            assert!(v.updates.check.requested);
            click(&mut v, tr("Back"));
            assert_eq!(v.about, Some(Page::Overview));
        }
        click(&mut v, tr("Help & tutorials"));
        let out = click(&mut v, tr("Feature Guide"));
        assert!(out.platform_output.commands.iter().any(|command| matches!(
            command, egui::OutputCommand::OpenUrl(link)
                if link.url == super::super::native_menu::FEATURE_GUIDE_URL && link.new_tab
        )));
        assert_eq!(v.file.as_deref(), Some(std::path::Path::new("private.png")));
        assert!(v.about.is_none() && v.shortcuts_open);
        assert_eq!(v.canvas.angle, 90.);
    }

    #[test]
    fn tab_and_enter_open_local_notes_and_escape_returns_to_the_photo() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.about = Some(Page::Overview);
        v.file = Some("portrait.jpg".into());
        v.canvas.angle = 17.;
        let draw = |v: &mut Viewer, key: Option<egui::Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                })
                .collect();
            let out = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| v.show_about(ctx, v.about.unwrap()),
            );
            assert!(out.platform_output.commands.is_empty());
            let tree = out.platform_output.accesskit_update.unwrap();
            tree.nodes
                .iter()
                .find_map(|(id, n)| {
                    (*id == tree.focus).then(|| n.label().unwrap_or_default().to_owned())
                })
                .unwrap_or_default()
        };
        for _ in 0..3 {
            draw(&mut v, None);
        }
        let mut focused = vec![];
        for _ in 0..12 {
            draw(&mut v, Some(egui::Key::Tab));
            let label = draw(&mut v, None);
            let notes = label.starts_with("What’s New");
            focused.push(label);
            if notes {
                break;
            }
        }
        assert!(
            focused.last().unwrap().starts_with("What’s New"),
            "{focused:?}"
        );
        draw(&mut v, Some(egui::Key::Enter));
        assert_eq!(v.about, Some(Page::News));
        draw(&mut v, None);
        draw(&mut v, None);
        draw(&mut v, Some(egui::Key::Escape));
        assert!(v.about.is_none());
        assert_eq!(
            v.file.as_deref(),
            Some(std::path::Path::new("portrait.jpg"))
        );
        assert_eq!(v.canvas.angle, 17.);
        #[cfg(not(mac_app_store))]
        assert!(!v.updates.check.requested);
    }

    #[test]
    fn short_windows_with_large_text_keep_the_footer_and_close_button_on_screen() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(354., 280.));
        for dark in [false, true] {
            ctx.set_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            });
            theme::apply(&ctx, v.layout);
            ctx.style_mut(|s| {
                for font in s.text_styles.values_mut() {
                    font.size *= 1.35;
                }
            });
            for lang in [
                Language::English,
                Language::German,
                Language::Turkish,
                Language::Greek,
            ] {
                lang.activate();
                for page in [
                    Page::Overview,
                    Page::News,
                    #[cfg(not(mac_app_store))]
                    Page::Updates,
                ] {
                    v.about = Some(page);
                    let mut draw = || {
                        ctx.run(
                            egui::RawInput {
                                screen_rect: Some(screen),
                                ..Default::default()
                            },
                            |ctx| v.show_about(ctx, page),
                        )
                    };
                    for _ in 0..3 {
                        draw();
                    }
                    let out = draw();
                    let tree = out.platform_output.accesskit_update.unwrap();
                    let buttons = tree
                        .nodes
                        .iter()
                        .filter(|(_, node)| {
                            node.role() == egui::accesskit::Role::Button
                                && node.label() == Some(tr("Close"))
                        })
                        .filter_map(|(_, node)| node.bounds())
                        .collect::<Vec<_>>();
                    assert_eq!(buttons.len(), 2, "{lang:?} {page:?}");
                    for b in buttons {
                        assert!(
                            b.x0 >= 0. && b.y0 >= 0. && b.x1 <= 354. && b.y1 <= 280.,
                            "{lang:?} {page:?} {b:?}"
                        );
                    }
                }
            }
        }
        Language::English.activate();
    }

    #[test]
    fn about_fits_both_themes_and_all_languages_at_minimum_window_size() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        v.about = Some(Page::Overview);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(680., 420.));
        let draw = |v: &mut Viewer| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| v.show_about(ctx, v.about.unwrap()),
            )
        };
        for style in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            theme::set_appearance(&ctx, style);
            theme::apply(&ctx, v.layout);
            for &lang in Language::ALL {
                lang.activate();
                theme::install_ui_font(&ctx, false);
                draw(&mut v);
                let out = draw(&mut v);
                let labels = out
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(labels.iter().filter(|&&s| s == version()).count(), 1);
                assert!(!labels.contains(&concat!("Seyir ", env!("CARGO_PKG_VERSION"))));
                #[cfg(mac_app_store)]
                {
                    assert!(!labels.contains(&tr("Check for Updates…")));
                    assert!(labels.iter().any(|s| s.contains("Mac App Store")));
                    assert!(!labels.iter().any(|s| s.contains("GitHub")));
                }
                assert_eq!(
                    ctx.style().visuals.dark_mode,
                    style == egui::ThemePreference::Dark
                );
                for label in [
                    "Seyir",
                    tr("Photo viewing and editing"),
                    &version(),
                    tr(v.updates.edition.check_label()),
                    tr("What’s New"),
                    tr("Close"),
                ] {
                    let bounds = out
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t) if t.galley.job.text == label => {
                                Some((s.clip_rect, t.visual_bounding_rect()))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("Missing {lang:?} {label}"));
                    assert!(
                        screen
                            .intersect(bounds.0)
                            .expand(1.)
                            .contains_rect(bounds.1),
                        "{lang:?} {label} clipped: {bounds:?}"
                    );
                }
            }
        }
        Language::English.activate();
    }
}
