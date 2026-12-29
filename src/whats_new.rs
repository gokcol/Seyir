//! Release highlights are bundled so the first launch after an update works offline.
use super::panel_ui::{self, Glyph};
use crate::{
    i18n::{self, tr},
    updates::{VERSION, version_number},
};
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

const TITLE: &str = "What’s New";
const LANGUAGES: &str = "Choose from 23 languages";
pub(super) const WELCOME_WIDTH: f32 = 536.;

const HIGHLIGHTS: [(Glyph, &str, &str); 3] = [
    (
        Glyph::Enhance,
        "New",
        "Search for Curves, file size or EXIF to find the right tool.",
    ),
    (
        Glyph::Stack,
        "Improved",
        "After an interruption, reopen the same .seyir project to recover your changes.",
    ),
    (
        Glyph::Check,
        "Fixed",
        "Floating panels move out of the way of your selection when there’s room.",
    ),
];

const HISTORY: [(&str, &[&str]); 3] = [
    (
        "4.8.0",
        &[
            "Adjust a single color or grade shadows, midtones and highlights.",
            "Paint light or shade on a photo or a selection.",
            "Repeat an effect, copy a stack or blend a layer with the photo.",
        ],
    ),
    (
        "4.7.0",
        &["Group areas and objects in Applied adjustments. Each keeps its own settings."],
    ),
    (
        "4.6.0",
        &["Try a gradient, a blurred photo or colors from your collage."],
    ),
];

pub(super) fn history(ui: &mut Ui) {
    ui.strong(tr("Earlier"));
    for (version, notes) in HISTORY {
        egui::CollapsingHeader::new(format!("Seyir {version}")).show(ui, |ui| {
            for text in notes {
                i18n::paragraph(ui, text, false);
            }
        });
    }
}

#[derive(Default)]
pub(super) enum Notice {
    #[default]
    Hidden,
    Pending(PathBuf),
    Visible,
}

impl Notice {
    pub(super) fn load() -> Self {
        crate::path_list::config_path("whats-new-version")
            .map(Self::load_at)
            .unwrap_or_default()
    }

    fn load_at(path: PathBuf) -> Self {
        // Pre-2.3 installations have preferences or browsing history but no version marker.
        if !path.exists()
            && ![
                "layout",
                "recent-images",
                "folder-positions",
                "favourite-folders",
            ]
            .iter()
            .any(|name| path.with_file_name(name).is_file())
        {
            let _ = claim(&path);
            Self::Hidden
        } else {
            Self::Pending(path)
        }
    }

    /// A launch from Finder or Explorer must not consume the one-time notice.
    /// Keep it available until the user reaches an empty, unobstructed start screen.
    pub(super) fn on_start_screen(&mut self) -> bool {
        if let Self::Pending(path) = self {
            *self = if claim(path).unwrap_or(false) {
                Self::Visible
            } else {
                Self::Hidden
            };
        }
        matches!(self, Self::Visible)
    }
}

fn claim(path: &Path) -> io::Result<bool> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Separate windows can start at the same time. Only one should display the card.
    let mut marker = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    crate::path_list::try_lock(&marker)?;
    let mut previous = String::new();
    marker.read_to_string(&mut previous)?;
    if version_number(previous.trim()) >= version_number(VERSION) {
        return Ok(false);
    }
    marker.rewind()?;
    marker.set_len(0)?;
    marker.write_all(VERSION.as_bytes())?;
    // Release the claim even if a concurrent launch briefly inherited the file.
    marker.unlock()?;
    Ok(true)
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Action {
    None,
    Dismiss,
    Language,
}

/// A small landscape in the colours of the Seyir icon. Painted at the
/// viewport's scale so it stays crisp on high-density screens.
fn skyline(ui: &Ui, rect: egui::Rect, ink: egui::Color32) {
    use egui::{Color32, Shape, Stroke};
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let point = |x: f32, y: f32| rect.left_top() + vec2(rect.width() * x, rect.height() * y);
    let gold = if ui.visuals().dark_mode {
        Color32::from_rgb(251, 188, 109)
    } else {
        Color32::from_rgb(246, 150, 62)
    };
    let sun = point(0.61, 0.39);
    let motion = crate::theme::smooth(ui.ctx()) && ui.rect_contains_pointer(rect);
    let phase = if motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        ui.input(|i| (i.time * 0.35).fract() as f32)
    } else {
        0.4
    };
    let progress = (1. - (phase * std::f32::consts::TAU).cos()) * 0.5;
    // A live example of adjusting only the sky above the selected ridge.
    let sky = Color32::from_rgb(87, 168, 231).lerp_to_gamma(gold, progress);
    p.rect_filled(rect, 8, sky.gamma_multiply(0.26));
    let gold = gold.lerp_to_gamma(Color32::from_rgb(250, 108, 63), progress);
    p.circle_filled(sun, 16., gold.gamma_multiply(0.14));
    p.circle_filled(sun, 11., gold);
    let ridge = |x, y, span, colour| {
        p.add(Shape::convex_polygon(
            vec![point(x - span, 1.), point(x, y), point(x + span, 1.)],
            colour,
            Stroke::NONE,
        ));
    };
    ridge(0.34, 0.28, 0.34, ink.gamma_multiply(0.28));
    ridge(0.76, 0.49, 0.24, ink.gamma_multiply(0.53));
    ridge(0.5, 0.55, 0.5, ink.gamma_multiply(0.88));
    p.line_segment(
        [point(0.10, 0.88), point(0.90, 0.88)],
        (2., ui.visuals().window_fill()),
    );
    p.circle_filled(point(0.10 + 0.80 * progress, 0.88), 3.5, ink);
    for (x, y) in [(0.08, 0.35), (0.88, 0.16)] {
        let pt = point(x, y);
        p.line_segment([pt - vec2(0., 3.), pt + vec2(0., 3.)], (1.3, ink));
        p.line_segment([pt - vec2(3., 0.), pt + vec2(3., 0.)], (1.3, ink));
    }
}

/// Also available from About Seyir → What’s new.
pub(super) fn card(ui: &mut Ui, dismissible: bool) -> Action {
    use egui::Color32;
    let mut action = Action::None;
    let base = ui.visuals().window_fill();
    let dark = ui.visuals().dark_mode;
    let accents = if dark {
        [
            Color32::from_rgb(104, 222, 201),
            Color32::from_rgb(176, 166, 255),
            Color32::from_rgb(255, 186, 116),
            Color32::from_rgb(131, 191, 255),
        ]
    } else {
        [
            Color32::from_rgb(0, 112, 104),
            Color32::from_rgb(95, 74, 188),
            Color32::from_rgb(157, 82, 13),
            Color32::from_rgb(39, 95, 172),
        ]
    };
    let width = ui.available_width().min(WELCOME_WIDTH);
    ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        egui::Frame::new()
            .fill(base)
            .stroke(egui::Stroke::new(
                1.0_f32,
                base.lerp_to_gamma(accents[0], 0.28),
            ))
            .corner_radius(17)
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width((width - 30.).max(1.));
                ui.spacing_mut().item_spacing = vec2(9., 8.);
                ui.horizontal(|ui| {
                    let available = ui.available_width();
                    let reserve = if dismissible { 38. } else { 0. };
                    let title = tr(TITLE);
                    let font =
                        crate::theme::caption_size(ui, title, 20., available - reserve - 68.);
                    ui.vertical(|ui| {
                        ui.set_width((available - reserve - 80.).max(100.));
                        ui.spacing_mut().item_spacing.y = 3.;
                        ui.label(RichText::new(title).size(font).strong());
                        ui.label(
                            RichText::new(format!("SEYIR   /   {VERSION}"))
                                .size(11.)
                                .color(accents[0])
                                .strong(),
                        );
                    });
                    let space = (ui.available_width() - reserve).max(0.);
                    let (rect, _) = ui.allocate_exact_size(vec2(space, 44.), egui::Sense::hover());
                    if space > 32. {
                        skyline(ui, rect, accents[0]);
                    }
                    if dismissible
                        && panel_ui::browser_action(ui, Glyph::Close, "Dismiss").clicked()
                    {
                        action = Action::Dismiss;
                    }
                });
                ui.separator();
                let rtl = i18n::current().rtl();
                let row = if rtl {
                    Layout::right_to_left(Align::Min)
                } else {
                    Layout::left_to_right(Align::Min)
                };
                let column = Layout::top_down(if rtl { Align::Max } else { Align::Min });
                for ((icon, title, body), tone) in
                    HIGHLIGHTS.into_iter().zip(accents.into_iter().cycle())
                {
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.), row, |ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 10, base.lerp_to_gamma(tone, 0.15));
                        panel_ui::glyph(ui, rect.shrink(5.), icon, tone);
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.), column, |ui| {
                            ui.spacing_mut().item_spacing.y = 3.;
                            ui.label(RichText::new(tr(title)).strong().size(15.).color(tone));
                            i18n::paragraph(ui, body, false);
                        });
                    });
                    ui.add_space(4.);
                }
                let language =
                    egui::Button::new(RichText::new(tr(LANGUAGES)).strong().color(accents[0]))
                        .min_size(vec2(ui.available_width(), 32.))
                        .wrap()
                        .fill(base.lerp_to_gamma(accents[0], 0.13))
                        .corner_radius(10);
                if ui.vertical_centered(|ui| ui.add(language).clicked()).inner {
                    action = Action::Language;
                }
                if dismissible
                    && panel_ui::dialog_button(ui, Glyph::Check, "Dismiss", false).clicked()
                {
                    action = Action::Dismiss;
                }
            });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        OpenQueue,
        i18n::Language,
        viewer::{SettingsTab, Viewer},
    };

    #[test]
    fn earlier_releases_expand_offline_and_start_collapsed() {
        let ctx = egui::Context::default();
        let draw = |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, history);
                },
            )
        };
        let out = draw(vec![]);
        let pos = |out: &egui::FullOutput, label: &str| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        for (version, notes) in HISTORY {
            assert!(pos(&out, notes[0]).is_none());
            let target = pos(&draw(vec![]), &format!("Seyir {version}")).unwrap();
            for pressed in [true, false] {
                draw(vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            for _ in 0..15 {
                draw(vec![]);
            }
            let after = draw(vec![]);
            assert!(after.platform_output.commands.is_empty());
            assert!(pos(&after, notes[0]).is_some(), "{version}");
        }
    }

    #[test]
    fn first_install_skips_news_and_upgrades_show_it_only_once() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("whats-new-version");
        assert!(!Notice::load_at(path.clone()).on_start_screen());
        assert_eq!(fs::read_to_string(&path).unwrap(), VERSION);
        fs::write(&path, "2.2.0").unwrap();
        let mut first = Notice::load_at(path.clone());
        let mut other = Notice::load_at(path.clone());
        assert_eq!(fs::read_to_string(&path).unwrap(), "2.2.0");
        assert!(first.on_start_screen());
        assert!(first.on_start_screen());
        assert!(!other.on_start_screen());
        assert!(!Notice::load_at(path.clone()).on_start_screen());
        fs::write(&path, "100.0.0").unwrap();
        assert!(!Notice::load_at(path.clone()).on_start_screen());
        assert_eq!(fs::read_to_string(path).unwrap(), "100.0.0");
    }

    #[test]
    fn direct_opens_leave_the_card_pending_and_language_opens_interface_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("whats-new-version");
        fs::write(tmp.path().join("recent-images"), "").unwrap();
        let ctx = egui::Context::default();
        let mut viewer = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            OpenQueue::default(),
        );
        viewer.news = Notice::load_at(path.clone());
        viewer.file = Some(tmp.path().join("view.jpg"));
        viewer.loading = true;
        let draw = |viewer: &mut Viewer, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(860., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| viewer.image_stage(ui, false));
                },
            )
        };
        let _ = draw(&mut viewer, vec![]);
        assert!(!path.exists());
        viewer.loading = false;
        viewer.file = None;
        viewer.settings_tab = SettingsTab::Playback;
        let _ = draw(&mut viewer, vec![]);
        let top = draw(&mut viewer, vec![]);
        assert!(path.exists());
        let scroll = |viewer: &mut Viewer, delta| {
            let _ = draw(
                viewer,
                vec![
                    egui::Event::PointerMoved(egui::pos2(430., 320.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0., delta),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            for _ in 0..30 {
                let _ = draw(viewer, vec![]);
            }
            draw(viewer, vec![])
        };
        assert!(
            top.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==HIGHLIGHTS[0].2)
            )
        );
        let out = scroll(&mut viewer, -1200.);
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==HIGHLIGHTS.last().unwrap().2)));
        let pos = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == LANGUAGES => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("language shortcut");
        assert!((pos.x - 430.).abs() < 5., "card is off-center {pos:?}");
        for pressed in [true, false] {
            let _ = draw(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(viewer.settings_open && viewer.settings_tab == SettingsTab::Interface);
        viewer.settings_open = false;
        let title_y = scroll(&mut viewer, 1200.)
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == TITLE => {
                    Some(t.pos.y + t.galley.size().y * 0.5)
                }
                _ => None,
            })
            .unwrap();
        let close = egui::pos2(430. + WELCOME_WIDTH / 2. - 15. - 14., title_y);
        for pressed in [true, false] {
            let _ = draw(
                &mut viewer,
                vec![
                    egui::Event::PointerMoved(close),
                    egui::Event::PointerButton {
                        pos: close,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(matches!(viewer.news, Notice::Hidden));
        let out = draw(&mut viewer, vec![]);
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==TITLE))
        );
    }

    #[test]
    fn translated_cards_fit_both_themes() {
        let ctx = egui::Context::default();
        for &language in Language::ALL {
            language.activate();
            crate::theme::install_ui_font(&ctx, false);
            for key in [TITLE, LANGUAGES].into_iter().chain(
                HIGHLIGHTS
                    .into_iter()
                    .flat_map(|(_, title, body)| [title, body]),
            ) {
                assert!(
                    language.is_english() || tr(key) != key,
                    "{language:?} {key}"
                );
            }
            for dark in [false, true] {
                ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            // Measure the full scroll contents at the narrowest settings width.
                            vec2(280., 2400.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            assert_eq!(card(ui, true), Action::None);
                        });
                    },
                );
                let mut count = 0;
                for item in &out.shapes {
                    if let egui::Shape::Text(t) = &item.shape {
                        count += 1;
                        assert!(
                            item.clip_rect
                                .expand(2.)
                                .contains_rect(t.visual_bounding_rect()),
                            "{language:?} {} {:?} outside {:?}",
                            t.galley.text(),
                            t.visual_bounding_rect(),
                            item.clip_rect
                        );
                    }
                }
                assert!(
                    count >= HIGHLIGHTS.len() * 2 + 3,
                    "{language:?}: missing news content"
                );
            }
        }
        Language::English.activate();
    }
}
