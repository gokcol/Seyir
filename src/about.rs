//! The same About dialog is available from Settings and both platform menus.
use super::{
    SettingsTab, Viewer,
    panel_ui::{self, Glyph},
    whats_new,
};
use crate::{i18n::tr, theme};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};

const CREDIT: &str = "Image viewer by Orhan Gökçöl";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Page {
    Overview,
    News,
}

fn version() -> String {
    if cfg!(feature = "preview") {
        let number = option_env!("SEYIR_PREVIEW_NUMBER").unwrap_or("");
        format!("{VERSION} · {} {number}", tr("Preview"))
            .trim_end()
            .to_owned()
    } else {
        VERSION.to_owned()
    }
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

fn heading(ui: &mut Ui, icon: egui::TextureId, height: f32) -> bool {
    let diameter = (height * 0.62).min(96.);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let scene = Rect::from_min_max(area.min, area.max - vec2(0., diameter * 0.5 - 6.));
    landscape(ui, scene);
    let center = scene.center_bottom() - vec2(0., 6.);
    let mark = Rect::from_center_size(center, Vec2::splat(diameter));
    ui.painter().rect_filled(
        mark.shrink(2.).translate(vec2(0., 2.)),
        24,
        Color32::from_black_alpha(30),
    );
    ui.painter().image(
        icon,
        mark,
        Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.)),
        Color32::WHITE,
    );
    let rect = Rect::from_center_size(area.right_top() + vec2(-22., 22.), Vec2::splat(28.));
    let close = ui.interact(rect, ui.id().with("about-close"), Sense::click());
    close.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Close")));
    ui.painter().circle_filled(
        rect.center(),
        13.,
        Color32::from_black_alpha(if close.hovered() || close.has_focus() {
            160
        } else {
            88
        }),
    );
    panel_ui::glyph(ui, rect.shrink(6.), Glyph::Close, Color32::WHITE);
    close.on_hover_text(tr("Close")).clicked()
}

fn version_button(ui: &mut Ui) {
    let version = version();
    let os = if cfg!(windows) { "Windows" } else { "macOS" };
    let info = format!("Seyir {version} · {os} · {}", std::env::consts::ARCH);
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
        RichText::new(version).strong().color(ink).size(13.),
        egui::Atom::custom(id, Vec2::splat(15.)),
    ))
    .fill(ui.visuals().window_fill().lerp_to_gamma(ink, 0.11))
    .stroke(Stroke::NONE)
    .corner_radius(15)
    .min_size(vec2(106., 29.))
    .atom_ui(ui);
    if let Some(rect) = button.rect(id) {
        panel_ui::glyph(
            ui,
            rect,
            if copied { Glyph::Check } else { Glyph::Copy },
            ink,
        );
    }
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

impl Viewer {
    pub(super) fn show_about(&mut self, ctx: &egui::Context, frame: &eframe::Frame, page: Page) {
        let bounds = ctx.content_rect();
        let max_width = if page == Page::News {
            whats_new::WELCOME_WIDTH
        } else {
            380.
        };
        let width = (bounds.width() - 48.).clamp(260., max_width);
        let height = (bounds.height() - 44.).max(236.);
        let response = egui::Modal::new(egui::Id::new(("about-seyir", page)))
            .frame(theme::floating(ctx).corner_radius(20).inner_margin(9))
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(8., 4.);
                if page == Page::News {
                    self.about_news(ui, height);
                    return;
                }
                // Keep the controls within reach on a short window, even during a check.
                let footer = if theme::touch(ctx) { 44. } else { 34. };
                let banner = (height - 268. - footer).clamp(72., 169.);
                if heading(ui, self.app_icon.id(), banner) {
                    ui.close();
                }
                let body = height - banner - footer - ui.spacing().item_spacing.y;
                egui::ScrollArea::vertical()
                    .id_salt("about-details")
                    .max_height(body)
                    .min_scrolled_height(body)
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.about_details(ui, frame));
                panel_ui::close_footer(ui);
            });
        if response.should_close() {
            self.about = None;
        }
    }

    fn about_details(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let width = ui.available_width();
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Seyir").size(31.).strong());
            let size = theme::caption_size(ui, tr(CREDIT), 14., width - 12.);
            ui.label(RichText::new(tr(CREDIT)).size(size).weak());
            ui.add_space(4.);
            version_button(ui);
            self.updates.show(ui, frame);
        });
        ui.add_space(8.);
        ui.allocate_ui_with_layout(
            vec2(width, 38.),
            Layout::left_to_right(Align::Center),
            |ui| {
                let side = (width - 8.) * 0.5;
                let action = |ui: &mut Ui, label: &str, glyph| {
                    let label = tr(label);
                    let size = theme::caption_size(ui, label, 13., side - 42.);
                    let id = ui.id().with(label);
                    let button = egui::Button::new((
                        egui::Atom::custom(id, Vec2::splat(17.)),
                        RichText::new(label).size(size),
                    ))
                    .min_size(vec2(side, 38.))
                    .corner_radius(11)
                    .atom_ui(ui);
                    if let Some(rect) = button.rect(id) {
                        panel_ui::glyph(ui, rect, glyph, ui.visuals().text_color());
                    }
                    button.response.clicked()
                };
                if action(ui, "What’s new", Glyph::Enhance) {
                    self.about = Some(Page::News);
                }
                if action(ui, "Keyboard Shortcuts", Glyph::Keyboard) {
                    self.shortcuts_open = true;
                    ui.close();
                }
            },
        );

        #[cfg(windows)]
        if self.review != crate::review::Review::Unavailable {
            ui.vertical_centered(|ui| self.review_button(ui));
        }
        #[cfg(mac_app_store)]
        ui.vertical_centered(|ui| {
            if ui.link(tr("Privacy & Support")).clicked() && !crate::mac_store::open_support() {
                self.report(Err("gokcol@gmail.com".into()));
                ui.close();
            }
        });
    }

    fn about_news(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal(|ui| {
            if panel_ui::dialog_button(ui, Glyph::Previous, "Back", false).clicked() {
                self.about = Some(Page::Overview);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if panel_ui::close_button(ui).clicked() {
                    ui.close();
                }
                #[cfg(all(target_os = "macos", feature = "github-updates", not(mac_app_store)))]
                ui.hyperlink_to(tr("Release notes"), crate::updates::RELEASES_URL);
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("about-highlights")
            .max_height(height - 90.)
            .min_scrolled_height(height - 90.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if whats_new::card(ui, false) == whats_new::Action::Language {
                    self.settings_tab = SettingsTab::Interface;
                    self.settings_open = true;
                    ui.close();
                }
            });
        panel_ui::close_footer(ui);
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
                |ctx| v.show_about(ctx, &eframe::Frame::_new_kittest(), v.about.unwrap()),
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
        assert!(out.platform_output.commands.iter().any(|c| matches!(c,egui::OutputCommand::CopyText(s) if s.contains(VERSION) && s.contains(std::env::consts::ARCH) && !s.contains("private.png"))));
        assert_eq!(v.about, Some(Page::Overview));
        click(&mut v, tr("What’s new"));
        assert_eq!(v.about, Some(Page::News));
        assert!(!v.settings_open);
        frame(&mut v, vec![]);
        let news = frame(&mut v, vec![]);
        let shows = |label: &str| {
            news.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==label))
        };
        assert!(shows(tr("What’s new")));
        assert!(shows(&format!("SEYIR   /   {VERSION}")));
        assert_eq!(
            shows(tr("Release notes")),
            cfg!(all(
                target_os = "macos",
                feature = "github-updates",
                not(mac_app_store)
            ))
        );
        click(&mut v, tr("Back"));
        assert_eq!(v.about, Some(Page::Overview));
        click(&mut v, tr("Keyboard Shortcuts"));
        assert!(v.about.is_none() && v.shortcuts_open);
        assert_eq!(v.canvas.angle, 90.);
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
                |ctx| v.show_about(ctx, &eframe::Frame::_new_kittest(), v.about.unwrap()),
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
                    assert!(!labels.contains(&tr("Check for Updates")));
                    assert!(labels.iter().any(|s| s.contains("Mac App Store")));
                    assert!(!labels.iter().any(|s| s.contains("GitHub")));
                }
                assert_eq!(
                    ctx.style().visuals.dark_mode,
                    style == egui::ThemePreference::Dark
                );
                for label in [
                    "Seyir",
                    tr(CREDIT),
                    &version(),
                    #[cfg(any(windows, all(feature = "github-updates", not(mac_app_store))))]
                    tr("Check for Updates"),
                    tr("What’s new"),
                    tr("Keyboard Shortcuts"),
                    #[cfg(mac_app_store)]
                    tr("Privacy & Support"),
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
