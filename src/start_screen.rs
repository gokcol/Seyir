//! A quiet landing page. Folder and history names appear only when requested.
use super::{
    PickKind, Viewer,
    panel_ui::{self, ActionButton, Glyph},
    path_name,
};
use crate::i18n::tr;
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Stroke, Vec2, vec2};

fn action(ui: &mut egui::Ui, label: &str, icon: Glyph, primary: bool, width: f32) -> bool {
    let ink = if primary {
        Color32::WHITE
    } else {
        ui.visuals().text_color()
    };
    let fill = if primary {
        Color32::from_rgb(21, 101, 119)
    } else {
        ui.visuals().window_fill()
    };
    let id = ui.id().with(label);
    let size = crate::theme::caption_size(ui, tr(label), 14., width - 42.);
    let button = egui::Button::new((
        egui::Atom::custom(id, vec2(18., 18.)),
        RichText::new(tr(label)).size(size).color(ink).strong(),
    ))
    .min_size(vec2(width, 42.))
    .corner_radius(12)
    .fill(fill)
    .stroke(if primary {
        Stroke::new(1_f32, Color32::from_rgb(50, 148, 156))
    } else {
        ui.visuals().window_stroke
    });
    let drawn = button.atom_ui(ui);
    if let Some(rect) = drawn.rect(id) {
        panel_ui::glyph(ui, rect, icon, ink);
    }
    drawn.response.clicked()
}

impl Viewer {
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_size();
        if available.x < 306. || available.y < 228. {
            ui.add_space((available.y * 0.5 - 79.).max(0.));
            self.open_prompt(ui);
            return;
        }
        let shortcuts = !self.browse.private
            && (!self.recents.paths().is_empty() || !self.favourites.folders().is_empty())
            && available.y >= 304.;
        let mut height = if shortcuts { 288. } else { 240. };
        let search = available.y >= height + 62.;
        if search {
            height += 42.;
        }
        ui.add_space(((available.y - height) * 0.5 - 14.).max(0.));
        let width = available.x.min(388.);
        let (area, _) = ui.allocate_exact_size(vec2(width, 103.), egui::Sense::hover());
        let center = area.center();
        let accent = if ui.visuals().dark_mode {
            Color32::from_rgb(106, 218, 209)
        } else {
            Color32::from_rgb(18, 122, 125)
        };
        let amber = Color32::from_rgb(239, 157, 72);
        let painter = ui.painter();
        // The thin contours echo the landscape in the app icon.
        for side in [-1., 1.] {
            let color = if side < 0. { accent } else { amber };
            for n in 0..3 {
                let points = (0..=60)
                    .map(|i| {
                        let t = i as f32 / 60.;
                        center
                            + vec2(
                                side * (35. + (width * 0.45 - 35.) * t),
                                5. + n as f32 * 7.
                                    + (t * 5.4 + n as f32 * 0.46).sin() * 10. * (1. - t),
                            )
                    })
                    .collect();
                painter.add(egui::Shape::line(
                    points,
                    Stroke::new(1.35_f32, color.gamma_multiply(0.48 - n as f32 * 0.12)),
                ));
            }
            let pt = center + vec2(side * width * 0.272, if side > 0. { -24. } else { -13. });
            painter.circle_filled(pt, 6., color.gamma_multiply(0.12));
            painter.circle_filled(pt, 2.6, color);
        }
        painter.image(
            self.app_icon.id(),
            Rect::from_center_size(center, Vec2::splat(98.)),
            Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.)),
            Color32::WHITE,
        );
        ui.label(RichText::new("Seyir").size(29.).strong());
        ui.add_space(11.);
        ui.allocate_ui_with_layout(
            vec2(width, 42.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                let side = (width - 10.) / 2.;
                if action(ui, "Open image", Glyph::Image, true, side) {
                    self.pick(PickKind::Image)
                }
                if action(ui, "Open Folder…", Glyph::Folder, false, side) {
                    self.pick(PickKind::Folder)
                }
            },
        );
        ui.add_space(5.);
        ui.label(RichText::new(tr("or drop it here")).weak().size(13.));
        if search {
            ui.add_space(8.);
            let key = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::K,
            ));
            if ui
                .add(
                    ActionButton::new(Glyph::Keyboard, "Find a command…")
                        .quiet()
                        .key(&key),
                )
                .clicked()
            {
                self.tools.search = Some(Default::default());
            }
        }
        #[cfg(not(mac_app_store))]
        if self.updates.check.badge() && available.y >= height + 56. {
            ui.add_space(6.);
            ui.allocate_ui(vec2(width.min(210.), 40.), |ui| self.release_badge(ui));
        }
        if shortcuts {
            ui.add_space(11.);
            ui.allocate_ui_with_layout(
                vec2(width, 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if !self.recents.paths().is_empty() {
                        let mut selected = None;
                        let recent = panel_ui::action(
                            ui,
                            Glyph::Image,
                            "Recent Images",
                            Some("Recent Images"),
                            false,
                        );
                        egui::Popup::menu(&recent)
                            .frame(crate::theme::floating(ui.ctx()))
                            .show(|ui| {
                                ui.set_width(245.);
                                egui::ScrollArea::vertical()
                                    .max_height(202.)
                                    .show(ui, |ui| {
                                        for path in self.recents.paths() {
                                            if ui
                                                .add(ActionButton::row(
                                                    Glyph::Image,
                                                    &path_name(path),
                                                ))
                                                .on_hover_text(path.display().to_string())
                                                .clicked()
                                            {
                                                selected = Some(path.clone());
                                                ui.close();
                                            }
                                        }
                                    });
                            });
                        if let Some(p) = selected {
                            self.open_input(ui.ctx(), vec![p]);
                        }
                    }
                    if !self.favourites.folders().is_empty() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.favourites_menu(ui)
                        });
                    }
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_screen_respects_privacy_and_small_windows() {
        let ctx = egui::Context::default();
        let mut v = Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        v.recents
            .record(&dir.path().join("private-image.png"))
            .unwrap();
        for dark in [false, true] {
            ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            for private in [false, true] {
                v.browse.private = private;
                let bounds = Rect::from_min_size(egui::Pos2::ZERO, vec2(680., 420.));
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| ui.vertical_centered(|ui| v.welcome(ui)));
                    },
                );
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.text()==tr("Find a command…")))
                );
                let mut history = false;
                let mut actions = 0;
                for s in &out.shapes {
                    if let egui::Shape::Text(t) = &s.shape {
                        let text = t.galley.text();
                        assert!(!text.contains("private-image"));
                        history |= text == tr("Recent Images");
                        if text == tr("Open image") || text == tr("Open Folder…") {
                            actions += 1;
                            assert!(
                                bounds.contains_rect(Rect::from_min_size(t.pos, t.galley.size()))
                            );
                        }
                    }
                }
                assert_eq!(actions, 2);
                assert_ne!(private, history);
            }
        }
    }
}
