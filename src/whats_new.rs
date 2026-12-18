//! Release highlights are bundled so the first launch after an update works offline.
use super::panel_ui::{self, Glyph};
use crate::{
    i18n::{self, tr},
    updates::version_number,
};
use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TITLE: &str = "What’s new";
const LANGUAGES: &str = "Choose from 17 languages";
const HIGHLIGHTS: [(Glyph, &str); 3] = [
    (Glyph::Image, "Press T to show or hide thumbnails."),
    (Glyph::Resize, "Double-tap to zoom in or fit the photo."),
    (Glyph::Folder, "Large folders are sorted in the background."),
];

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
    marker.try_lock()?;
    let mut previous = String::new();
    marker.read_to_string(&mut previous)?;
    if version_number(previous.trim()) >= version_number(VERSION) {
        return Ok(false);
    }
    marker.rewind()?;
    marker.set_len(0)?;
    marker.write_all(VERSION.as_bytes())?;
    Ok(true)
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Action {
    None,
    Dismiss,
    Language,
}

/// Used on the start screen and permanently available in Settings → Updates.
pub(super) fn card(ui: &mut Ui, dismissible: bool) -> Action {
    let mut action = Action::None;
    let accent = ui.visuals().selection.stroke.color;
    let base = ui.visuals().window_fill();
    let ink = ui.visuals().text_color();
    let (tint, color) = crate::theme::selected_tool_colors(base, accent, ink);
    let width = ui.available_width().min(384.);
    ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        egui::Frame::new()
            .fill(base)
            .stroke(egui::Stroke::new(1.0_f32, base.lerp_to_gamma(accent, 0.32)))
            .corner_radius(13)
            .inner_margin(egui::Margin::symmetric(14, 11))
            .show(ui, |ui| {
                ui.set_width((width - 30.).max(1.));
                ui.spacing_mut().item_spacing = vec2(8., 6.);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(24., 24.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 7, tint);
                    panel_ui::glyph(ui, rect.shrink(3.), Glyph::Enhance, color);
                    ui.label(RichText::new(tr(TITLE)).size(16.).strong());
                    ui.label(RichText::new(VERSION).color(color).strong());
                    if dismissible {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if panel_ui::browser_action(ui, Glyph::Close, "Dismiss").clicked() {
                                action = Action::Dismiss;
                            }
                        });
                    }
                });
                let language =
                    egui::Button::new(RichText::new(tr(LANGUAGES)).strong().color(color))
                        .min_size(vec2(ui.available_width(), 30.))
                        .wrap()
                        .fill(tint)
                        .corner_radius(7);
                if ui.vertical_centered(|ui| ui.add(language).clicked()).inner {
                    action = Action::Language;
                }
                for (icon, text) in HIGHLIGHTS {
                    ui.horizontal_top(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(16., 16.), egui::Sense::hover());
                        panel_ui::glyph(ui, rect, icon, color);
                        ui.vertical(|ui| i18n::paragraph(ui, text, false));
                    });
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
        viewer.settings_tab = SettingsTab::Updates;
        let _ = draw(&mut viewer, vec![]);
        let out = draw(&mut viewer, vec![]);
        assert!(path.exists());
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
        let title_y = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == TITLE => {
                    Some(t.pos.y + t.galley.size().y * 0.5)
                }
                _ => None,
            })
            .unwrap();
        let close = egui::pos2(430. + 192. - 15. - 14., title_y);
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
            for key in [TITLE, LANGUAGES]
                .into_iter()
                .chain(HIGHLIGHTS.map(|(_, k)| k))
            {
                assert!(
                    language == Language::English || tr(key) != key,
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
                            vec2(320., 420.),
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
                assert!(count >= 6, "{language:?}: missing news content");
            }
        }
        Language::English.activate();
    }
}
