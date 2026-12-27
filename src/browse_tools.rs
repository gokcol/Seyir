//! Transient controls that leave all six primary toolbars alone.
use super::{
    Viewer,
    panel_ui::{ActionButton, Glyph},
    path_name,
    view_tools::Tool,
};
use crate::{i18n::tr, theme};
use eframe::egui::{self, Color32, Rect, vec2};

#[derive(Clone, Copy)]
struct Jump {
    anchor: Rect,
    index: usize,
    dragging: bool,
}
fn jump_id() -> egui::Id {
    egui::Id::new("position-scrubber")
}

impl Viewer {
    pub(super) fn jump_target(&self, ui: &egui::Ui, rect: Rect) {
        if ui.rect_contains_pointer(rect)
            && ui.input(|i| !i.pointer.any_down() || i.pointer.primary_pressed())
            && let Some((current, total)) = self.image_position()
            && total > 1
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.ctx().data_mut(|d| {
                d.get_temp_mut_or_insert_with(jump_id(), || Jump {
                    anchor: rect,
                    index: current - 1,
                    dragging: false,
                })
                .anchor = rect;
            });
        }
    }
    pub(super) fn jump_number(&mut self, ctx: &egui::Context) {
        let Some(mut field) = self.tools.number.take() else {
            return;
        };
        let Some((current, total)) = self.image_position() else {
            return;
        };
        let mut choice = None;
        let modal = egui::Modal::new("jump-number".into())
            .frame(theme::floating(ctx).inner_margin(15))
            .show(ctx, |ui| {
                ui.set_width(320.);
                super::panel_ui::dialog_heading(ui, tr("Go to image"));
                ui.horizontal_wrapped(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut field)
                            .desired_width(88.)
                            .char_limit(10)
                            .hint_text(current.to_string()),
                    );
                    response.request_focus();
                    ui.label(format!("/ {total}"));
                    let value = field
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=total).contains(n));
                    if ui
                        .add_enabled(
                            value.is_some(),
                            ActionButton::new(Glyph::Next, "Go to image").compact(true),
                        )
                        .clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        choice = value;
                    }
                    if ui.add(ActionButton::new(Glyph::Close, "Cancel")).clicked() {
                        ui.close();
                    }
                });
            });
        if let Some(n) = choice {
            if current != n {
                self.navigate_to(
                    self.entries[self.entries.len() - total + n - 1]
                        .path
                        .clone(),
                    n > current,
                );
            }
        } else if !modal.should_close() && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.tools.number = Some(field);
        }
    }
    pub(super) fn quick_jump(&mut self, ctx: &egui::Context) {
        let Some(mut jump) = ctx.data_mut(|d| {
            let jump = d.get_temp::<Jump>(jump_id());
            d.remove::<Jump>(jump_id());
            jump
        }) else {
            return;
        };
        let Some((current, total)) = self.image_position() else {
            return;
        };
        if total < 2
            || self.image_dialog_open()
            || self.settings_open
            || self.tools.grid.is_some()
            || self.tools.review.active
            || self.slideshow.is_some()
            || egui::Popup::is_any_open(ctx)
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            return;
        }
        if ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| jump.anchor.contains(p))
        }) {
            self.tools.number = Some(String::new());
            return;
        }
        let first = self.entries.len() - total;
        jump.index = jump.index.min(total - 1);
        let mut choose = false;
        let mut request = None;
        let anchor = jump.anchor.left_top() - vec2(0., 5.);
        let width = (ctx.content_rect().width() - 48.).clamp(145., 320.);
        let rect = egui::Area::new("quick-jump".into())
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(anchor)
            .movable(false)
            .show(ctx, |ui| {
                theme::floating(ctx)
                    .inner_margin(10)
                    .corner_radius(14)
                    .show(ui, |ui| {
                        ui.set_width(width);
                        let (preview, _) =
                            ui.allocate_exact_size(vec2(width, 114.), egui::Sense::hover());
                        let (label, _) =
                            ui.allocate_exact_size(vec2(width, 19.), egui::Sense::hover());
                        let (track, response) =
                            ui.allocate_exact_size(vec2(width, 27.), egui::Sense::click_and_drag());
                        let rail = track.shrink2(vec2(7., 11.));
                        if (response.hovered()
                            || response.dragged()
                            || response.clicked()
                            || response.drag_stopped())
                            && let Some(p) = ui.input(|i| i.pointer.latest_pos())
                        {
                            jump.index =
                                (egui::remap_clamp(p.x, rail.x_range(), 0.0..=(total - 1) as f32))
                                    .round() as usize;
                        }
                        jump.dragging = response.dragged();
                        choose = response.clicked()
                            || response.drag_stopped()
                            || ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let accent = ui.visuals().selection.stroke.color;
                        let handle = egui::pos2(
                            egui::lerp(rail.x_range(), jump.index as f32 / (total - 1) as f32),
                            rail.center().y,
                        );
                        let painter = ui.painter();
                        painter.rect_filled(rail, 4, ui.visuals().widgets.inactive.bg_fill);
                        painter.line_segment(
                            [rail.left_center(), handle],
                            egui::Stroke::new(4_f32, accent),
                        );
                        painter.circle_filled(handle, 6., accent);
                        let path = &self.entries[first + jump.index].path;
                        if let Some(t) = self.thumbnails.texture(path) {
                            let sz = t.size_vec2();
                            egui::Image::new(t).corner_radius(7).paint_at(
                                ui,
                                Rect::from_center_size(
                                    preview.center(),
                                    sz * (preview.size() / sz).min_elem(),
                                ),
                            );
                        } else {
                            if self.thumbnails.online_only(path) {
                                super::panel_ui::cloud_preview(ui, preview);
                            }
                            request = Some(path.clone());
                        }
                        super::panel_ui::clipped_text(
                            ui,
                            label,
                            &format!("{} / {}   ·   {}", jump.index + 1, total, path_name(path)),
                            12.,
                            ui.visuals().text_color(),
                        );
                    })
            })
            .response
            .rect;
        if let Some(path) = request {
            self.request_thumbnails(vec![path]);
        }
        if choose {
            if current != jump.index + 1 {
                self.navigate_to(
                    self.entries[first + jump.index].path.clone(),
                    jump.index + 1 > current,
                );
            }
        } else if ctx.input(|i| {
            i.pointer.primary_down()
                && i.pointer
                    .press_origin()
                    .is_some_and(|p| jump.anchor.contains(p))
        }) || jump.dragging
            || ctx.input(|i| {
                i.pointer
                    .latest_pos()
                    .is_some_and(|p| rect.union(jump.anchor).expand(8.).contains(p))
            })
        {
            ctx.data_mut(|d| d.insert_temp(jump_id(), jump));
        }
    }

    pub(super) fn edge_controls(&mut self, ctx: &egui::Context) {
        let stage = ctx.content_rect();
        let pos = ctx.input(|i| i.pointer.latest_pos());
        if pos.is_some_and(|p| p.y > stage.bottom() - 72.) || egui::Popup::is_any_open(ctx) {
            self.focus_tools(ctx, stage);
        }
        if pos.is_some_and(|p| p.y < stage.top() + 60.) {
            egui::Area::new("borderless-handle".into())
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::CENTER_TOP)
                .fixed_pos(stage.center_top() + vec2(0., 6.))
                .movable(false)
                .show(ctx, |ui| {
                    theme::floating(ctx).inner_margin(6).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let grip = super::panel_ui::drag_grip(ui);
                            if ui
                                .interact(grip, ui.id().with("drag"), egui::Sense::drag())
                                .drag_started()
                            {
                                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                            }
                            if ui
                                .add(
                                    ActionButton::new(Glyph::Interface, "Exit Borderless")
                                        .key("Esc"),
                                )
                                .clicked()
                            {
                                Tool::Borderless.run(self, ctx);
                            }
                        })
                    });
                });
        }
    }

    pub(super) fn picking_color(&self, ui: &egui::Ui) -> bool {
        let held = ui.input(|i| {
            i.focused
                && !i.modifiers.command
                && !i.modifiers.alt
                && i.key_down(self.bindings.key(egui::Key::K))
        });
        (held || self.tools.pipette) && Tool::Picker.enabled(self)
    }

    pub(super) fn color_picker(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let ctx = ui.ctx();
        let Some(point) = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
        else {
            return;
        };
        let Some((image, _)) = &self.picture else {
            return;
        };
        let Some(at) = self.canvas.pixel_at(point, image.pixels.dimensions()) else {
            return;
        };
        let [r, g, b, _] = image.pixels[at].0;
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let rgb = format!("rgb({r}, {g}, {b})");
        if response.clicked() {
            ctx.copy_text(if ui.input(|i| i.modifiers.shift) {
                rgb
            } else {
                hex
            });
            self.tools.pipette = false;
            self.flash_caption("Copied");
            ctx.request_repaint();
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let size = vec2(200., 58.);
        let bounds = ctx.content_rect();
        let mut origin = point + vec2(15., 15.);
        if origin.x + size.x > bounds.right() {
            origin.x = point.x - size.x - 15.;
        }
        if origin.y + size.y > bounds.bottom() {
            origin.y = point.y - size.y - 15.;
        }
        let card = Rect::from_min_size(origin.max(bounds.min), size);
        let p = ui.painter();
        p.rect_filled(card, 11, ui.visuals().window_fill());
        p.rect_filled(
            Rect::from_min_size(card.min + vec2(8., 8.), vec2(42., 42.)),
            7,
            Color32::from_rgb(r, g, b),
        );
        p.text(
            card.min + vec2(57., 8.),
            egui::Align2::LEFT_TOP,
            format!("{hex}  ·  {}", tr("Copy")),
            egui::FontId::monospace(13.),
            ui.visuals().text_color(),
        );
        p.text(
            card.min + vec2(57., 31.),
            egui::Align2::LEFT_TOP,
            format!("{rgb}  ⇧"),
            egui::FontId::monospace(12.),
            ui.visuals().text_color(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, Pos2, RawInput, pos2};

    fn viewer(ctx: &egui::Context) -> Viewer {
        Viewer::new(
            &eframe::CreationContext::_new_kittest(ctx.clone()),
            Default::default(),
        )
    }
    fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        }
    }
    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }
    #[test]
    fn tap_position_then_enter_number_skips_folders_and_rejects_out_of_range() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx);
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("folder")).unwrap();
        let paths = ["a.png", "b.png", "c.png"].map(|name| root.path().join(name));
        for path in &paths {
            image::RgbaImage::new(8, 8).save(path).unwrap();
        }
        v.entries = crate::work::folder(root.path()).unwrap();
        v.folder = Some(root.path().into());
        v.file = Some(paths[0].clone());
        let target = Rect::from_min_size(pos2(24., 555.), vec2(175., 30.));
        let p = target.center();
        let frame = |v: &mut Viewer, events| {
            let _ = ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.jump_target(ui, target));
                v.quick_jump(ctx);
                v.jump_number(ctx);
            });
        };
        frame(&mut v, vec![]);
        frame(&mut v, vec![Event::PointerMoved(p), press(p, true)]);
        frame(&mut v, vec![press(p, false), Event::PointerGone]);
        assert!(v.tools.number.is_some());
        frame(&mut v, vec![]);
        let enter = || key_event(Key::Enter, Modifiers::NONE, true);
        v.tools.number = Some("4".into());
        frame(&mut v, vec![enter()]);
        assert!(v.tools.number.is_some());
        assert_eq!(v.file.as_ref(), Some(&paths[0]));
        frame(&mut v, vec![key_event(Key::Enter, Modifiers::NONE, false)]);
        v.tools.number = Some("3".into());
        frame(&mut v, vec![enter()]);
        assert!(v.tools.number.is_none());
        assert_eq!(v.file.as_ref(), Some(&paths[2]));
    }
    #[test]
    fn quick_jump_skips_directories_and_waits_for_release() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx);
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("folder")).unwrap();
        let paths = ["1.png", "2.png", "3.png"].map(|n| root.path().join(n));
        for path in &paths {
            image::RgbaImage::new(5, 5).save(path).unwrap();
        }
        v.entries = crate::work::folder(root.path()).unwrap();
        v.folder = Some(root.path().into());
        v.file = Some(paths[0].clone());
        assert_eq!(v.image_position(), Some((1, 3)));
        let target = Rect::from_min_size(pos2(24., 555.), vec2(175., 30.));
        let frame = |v: &mut Viewer, events| {
            let _ = ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.jump_target(ui, target));
                v.quick_jump(ctx);
            });
        };
        frame(&mut v, vec![Event::PointerMoved(target.center())]);
        for _ in 0..3 {
            frame(&mut v, vec![]);
        }
        let pop = egui::AreaState::load(&ctx, "quick-jump".into())
            .unwrap()
            .rect();
        let from = pop.left_bottom() + vec2(23., -24.);
        let to = pop.right_bottom() - vec2(23., 24.);
        frame(&mut v, vec![Event::PointerMoved(from), press(from, true)]);
        frame(&mut v, vec![Event::PointerMoved(to)]);
        assert!(ctx.data(|d| {
            d.get_temp::<Jump>(jump_id())
                .is_some_and(|j| j.dragging && j.index == 2)
        }));
        assert_eq!(v.file.as_ref(), Some(&paths[0]));
        frame(&mut v, vec![press(to, false)]);
        assert_eq!(v.file.as_ref(), Some(&paths[2]));
    }

    fn color_sample(ctx: &egui::Context) -> Viewer {
        let mut v = viewer(ctx);
        let pixels = image::RgbaImage::from_pixel(40, 40, image::Rgba([16, 25, 255, 255]));
        let tex = super::super::load_texture(ctx, "sample", &pixels);
        v.picture = Some((
            std::sync::Arc::new(crate::decode::Decoded {
                pixels,
                format: "PNG".into(),
            }),
            tex,
        ));
        v
    }

    fn key_event(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
        Event::Key {
            key,
            modifiers,
            pressed,
            physical_key: None,
            repeat: false,
        }
    }

    #[test]
    fn overlay_filters_by_resolution_camera_or_date_and_clears_on_repeat() {
        use super::super::{Capture, browse::MatchPhoto};
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("photo.png");
        v.picture.as_ref().unwrap().0.pixels.save(&file).unwrap();
        v.folder = Some(tmp.path().to_owned());
        v.file = Some(file.clone());
        v.tools.info = true;
        v.info.overlay = Some(Capture {
            byte_len: 2000,
            details: vec![
                ("Camera model".into(), "X20".into()),
                ("Date taken".into(), "2025:04:02 11:25:18".into()),
            ],
        });
        let frame = |v: &mut Viewer, events| {
            ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.image_pane(ui, false));
            })
        };
        for (line, expect) in [
            ("40 × 40", MatchPhoto::Dimensions([40, 40])),
            (
                "X20",
                MatchPhoto::Camera("Camera model".into(), "X20".into()),
            ),
            ("2025-04-02", MatchPhoto::day("2025:04:02").unwrap()),
        ] {
            frame(&mut v, vec![]);
            let out = frame(&mut v, vec![]);
            let pos = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with(line) => {
                        Some(t.pos + vec2(9., 7.))
                    }
                    _ => None,
                })
                .expect("overlay label");
            for expected in [Some(expect), None] {
                frame(&mut v, vec![Event::PointerMoved(pos)]);
                for down in [true, false] {
                    frame(&mut v, vec![Event::PointerMoved(pos), press(pos, down)]);
                }
                assert_eq!(v.browse.scope.filter.exact, expected);
                assert_eq!(v.file.as_ref(), Some(&file));
                assert!(v.picture.is_some());
            }
        }
    }
    #[test]
    fn photo_menu_shortcuts_work_in_window_and_fullscreen() {
        let temp = tempfile::tempdir().unwrap();
        for fullscreen in [false, true] {
            let ctx = egui::Context::default();
            let mut v = color_sample(&ctx);
            v.browse = Default::default();
            let photo = temp.path().join("sample.png");
            let original = v.picture.as_ref().unwrap().0.clone();
            original.pixels.save(&photo).unwrap();
            v.original = Some(original);
            v.file = Some(photo);
            let frame = |v: &mut Viewer, events| {
                let mut raw = input(events);
                raw.viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .fullscreen = Some(fullscreen);
                ctx.run(raw, |ctx| {
                    v.shortcuts(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, fullscreen));
                })
            };
            frame(&mut v, vec![]);
            let image_menu = v.tools.image_menu_id.unwrap();
            for popup in [None, Some(image_menu), Some(crate::chrome::more_menu_id())] {
                let tap = |v: &mut Viewer, key| {
                    if let Some(id) = popup {
                        egui::Popup::open_id(&ctx, id);
                        assert!(v.photo_menu_open(&ctx));
                    }
                    frame(
                        v,
                        [true, false]
                            .map(|down| key_event(key, Modifiers::NONE, down))
                            .to_vec(),
                    );
                    assert!(!egui::Popup::is_any_open(&ctx), "{key:?} with {popup:?}");
                };
                tap(&mut v, Key::Num1);
                assert_eq!(v.canvas.zoom, Some(1.));
                tap(&mut v, Key::Plus);
                assert_eq!(v.canvas.zoom, Some(1.25));
                tap(&mut v, Key::Minus);
                assert_eq!(v.canvas.zoom, Some(1.));
                tap(&mut v, Key::Num0);
                assert_eq!(v.canvas.zoom, None);
                for on in [true, false] {
                    tap(&mut v, Key::I);
                    assert_eq!(v.tools.info, on);
                    tap(&mut v, Key::H);
                    assert_eq!(v.tools.focus.is_some(), on);
                    tap(&mut v, Key::K);
                    assert_eq!(v.tools.pipette, on);
                    tap(&mut v, Key::P);
                    assert_eq!(v.picked(), on);
                }
            }
            v.bindings = serde_json::from_str(r#"["G","P","R","C","T","J","H","D","Z"]"#).unwrap();
            for (key, info, picker) in [
                (Key::I, false, false),
                (Key::J, true, false),
                (Key::D, true, true),
                (Key::D, true, false),
                (Key::J, false, false),
            ] {
                egui::Popup::open_id(&ctx, image_menu);
                frame(
                    &mut v,
                    [true, false]
                        .map(|down| key_event(key, Modifiers::NONE, down))
                        .to_vec(),
                );
                assert_eq!((v.tools.info, v.tools.pipette), (info, picker));
                egui::Popup::close_all(&ctx);
            }
            egui::Popup::open_id(&ctx, image_menu);
            frame(&mut v, vec![Event::Copy]);
            assert!(v.copying && !v.photo_menu_open(&ctx));
        }
    }

    #[test]
    fn photo_menu_shortcuts_preserve_text_and_other_popup_input() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let more = crate::chrome::more_menu_id();
        let shortcut = |v: &mut Viewer, key, mods| {
            let mut raw = input(
                [true, false]
                    .map(|down| key_event(key, mods, down))
                    .to_vec(),
            );
            raw.modifiers = mods;
            let _ = ctx.run(raw, |ctx| v.shortcuts(ctx));
        };
        let other = egui::Id::new("folder sort");
        egui::Popup::open_id(&ctx, other);
        shortcut(&mut v, Key::H, Modifiers::NONE);
        assert!(v.tools.focus.is_none() && egui::Popup::is_id_open(&ctx, other));
        egui::Popup::close_all(&ctx);
        for key in [Key::ArrowRight, Key::ArrowLeft, Key::Enter, Key::Escape] {
            let _ = ctx.run(input(vec![key_event(key, Modifiers::NONE, true)]), |ctx| {
                egui::Popup::open_id(ctx, more);
                v.shortcuts(ctx);
                assert!(
                    v.photo_menu_open(ctx) && ctx.input(|i| i.key_pressed(key)),
                    "{key:?}"
                );
            });
        }
        egui::Popup::open_id(&ctx, more);
        shortcut(&mut v, Key::K, Modifiers::COMMAND);
        assert!(!v.photo_menu_open(&ctx) && !v.tools.pipette && v.tools.search.is_some());
        v.tools.search = None;
        let mut text = String::new();
        for key in [None, Some(Key::Num1), Some(Key::H), Some(Key::K)] {
            let events = key
                .into_iter()
                .map(|k| key_event(k, Modifiers::NONE, true))
                .collect();
            let _ = ctx.run(input(events), |ctx| {
                if key.is_some() {
                    assert!(super::super::native_menu::text_focused(ctx));
                    v.shortcuts(ctx);
                }
                egui::CentralPanel::default()
                    .show(ctx, |ui| ui.text_edit_singleline(&mut text).request_focus());
            });
        }
        assert!(v.canvas.zoom.is_none() && v.tools.focus.is_none() && !v.tools.pipette);
    }

    #[test]
    fn photo_menu_accepts_mac_and_windows_command_keys_without_running_unmodified_actions() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let menu = crate::chrome::more_menu_id();
        for mac in [true, false] {
            ctx.set_os(if mac {
                egui::os::OperatingSystem::Mac
            } else {
                egui::os::OperatingSystem::Windows
            });
            let command = Modifiers {
                command: true,
                mac_cmd: mac,
                ctrl: !mac,
                ..Modifiers::NONE
            };
            for (mods, keys) in [
                (
                    command,
                    &[
                        Key::O,
                        Key::S,
                        Key::V,
                        Key::C,
                        Key::P,
                        Key::K,
                        Key::F,
                        Key::Z,
                        Key::Y,
                        Key::Comma,
                    ][..],
                ),
                (command | Modifiers::SHIFT, &[Key::S, Key::Z]),
                (Modifiers::SHIFT, &[Key::O, Key::Plus]),
                (
                    Modifiers::NONE,
                    &[
                        Key::G,
                        Key::T,
                        Key::Z,
                        Key::R,
                        Key::C,
                        Key::F1,
                        Key::F9,
                        Key::F11,
                    ],
                ),
            ] {
                for &key in keys {
                    // Exercise routing without starting a system dialog or printing.
                    let _ = ctx.run(
                        input(
                            [true, false]
                                .map(|down| key_event(key, mods, down))
                                .to_vec(),
                        ),
                        |ctx| {
                            egui::Popup::open_id(ctx, menu);
                            v.dismiss_menu_for_shortcut(ctx);
                            assert!(
                                !v.photo_menu_open(ctx) && ctx.input(|i| i.key_pressed(key)),
                                "{key:?} {mods:?}"
                            );
                        },
                    );
                }
            }
            let mut raw = input(vec![
                key_event(Key::K, command, true),
                key_event(Key::K, command, false),
            ]);
            raw.modifiers = command;
            egui::Popup::open_id(&ctx, menu);
            let _ = ctx.run(raw, |ctx| v.shortcuts(ctx));
            assert!(v.tools.search.take().is_some() && !v.tools.pipette);
        }
    }

    #[test]
    fn photo_menu_picker_tap_arms_one_sample_hold_ends_on_release() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let point = pos2(400., 300.);
        let frame = |v: &mut Viewer, time, events| {
            let mut raw = input(events);
            raw.time = Some(time);
            ctx.run(raw, |ctx| {
                v.shortcuts(ctx);
                egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, false));
            })
        };
        let k = |down| key_event(Key::K, Modifiers::NONE, down);
        frame(&mut v, 0., vec![Event::PointerMoved(point)]);
        egui::Popup::open_id(&ctx, v.tools.image_menu_id.unwrap());
        frame(&mut v, 0.1, vec![k(true)]);
        frame(&mut v, 0.2, vec![k(false)]);
        assert!(v.tools.pipette);
        frame(&mut v, 1., vec![press(point, true)]);
        let out = frame(&mut v, 1.1, vec![press(point, false)]);
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s=="#1019FF"))
        );
        assert!(!v.tools.pipette);
        frame(&mut v, 2., vec![k(true)]);
        assert!(v.tools.pipette);
        frame(&mut v, 2.6, vec![k(false)]);
        assert!(!v.tools.pipette);
        frame(&mut v, 3., vec![k(true), k(false)]);
        frame(
            &mut v,
            3.1,
            vec![key_event(Key::Escape, Modifiers::NONE, true)],
        );
        assert!(!v.tools.pipette);
    }

    #[test]
    fn focus_hint_expires_without_disabling_peaking_or_reappearing_on_navigation() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let frame = |v: &mut Viewer, key: Option<Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                })
                .collect();
            let out = ctx.run(input(events), |ctx| {
                if ctx.current_pass_index() == 0 {
                    v.extra_keys(ctx);
                }
                egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, true));
            });
            out.shapes.iter().any(|s| {
                matches!(&s.shape,
                egui::Shape::Text(t) if t.galley.text().starts_with("Focus check"))
            })
        };
        for layout in [
            crate::layout::Layout::FloatingControls,
            crate::layout::Layout::StudioDesk,
        ] {
            v.layout = layout;
            v.report(Ok("Image edit undone.".into()));
            assert!(frame(&mut v, Some(Key::H)));
            assert!(v.status.is_empty() && v.status_until.is_none());
            v.browse.note.as_mut().unwrap().1 -= std::time::Duration::from_secs(2);
            assert!(!frame(&mut v, None));
            v.picture = color_sample(&ctx).picture.take();
            assert!(!frame(&mut v, None));
            assert!(v.tools.focus.is_some());
            assert!(!frame(&mut v, Some(Key::H)));
            assert!(v.tools.focus.is_none());
            Tool::Focus.run(&mut v, &ctx);
            assert!(frame(&mut v, None));
            assert!(!frame(&mut v, Some(Key::Escape)));
            assert!(v.tools.focus.is_none());
        }
    }

    #[test]
    fn menu_picker_dismisses_the_swatch_and_only_shows_a_temporary_confirmation() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let p = pos2(400., 300.);
        let frame = |v: &mut Viewer, events| {
            ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, true));
            })
        };
        let shows = |out: &egui::FullOutput, text: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(text)))
        };
        Tool::Picker.run(&mut v, &ctx);
        frame(&mut v, vec![Event::PointerMoved(p)]);
        assert!(shows(&frame(&mut v, vec![press(p, true)]), "#1019FF"));
        let out = frame(&mut v, vec![press(p, false)]);
        assert!(!shows(&out, "#1019FF"));
        assert!(!v.tools.pipette && v.status.is_empty());
        assert!(
            out.platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "#1019FF"))
        );
        assert!(shows(&frame(&mut v, vec![]), "Copied"));
        v.browse.note.as_mut().unwrap().1 -= std::time::Duration::from_secs(2);
        let out = frame(&mut v, vec![]);
        assert!(!shows(&out, "Copied") && !shows(&out, "#1019FF"));
    }

    #[test]
    fn picker_copies_hex_and_rgb_even_with_canvas_focus() {
        let ctx = egui::Context::default();
        let mut v = color_sample(&ctx);
        let p = pos2(400., 300.);
        let mut frame = |events, shift| {
            let mut raw = input(events);
            raw.modifiers.shift = shift;
            ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| v.image_stage(ui, true));
            })
        };
        frame(vec![Event::PointerMoved(p)], false);
        frame(
            vec![Event::Key {
                key: Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            false,
        );
        for (shift, expected) in [(false, "#1019FF"), (true, "rgb(16, 25, 255)")] {
            frame(vec![press(p, true)], shift);
            let out = frame(vec![press(p, false)], shift);
            assert!(
                out.platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(s) if s==expected))
            );
        }
        assert!(v.canvas.zoom.is_none());
        assert!(v.status.is_empty());
    }

    #[test]
    fn borderless_keys_preserve_normal_panels() {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx);
        v.browser = true;
        v.info.visible = false;
        for key in [Key::F9, Key::Escape] {
            let event = Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let out = ctx.run(input(vec![event]), |ctx| v.shortcuts(ctx));
            let normal = key == Key::Escape;
            assert_eq!(v.browser, normal);
            assert_eq!(v.tools.borderless.is_none(), normal);
            assert!(
                out.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|c| matches!(c,egui::ViewportCommand::Decorations(on) if *on==normal))
            );
        }
    }
}
