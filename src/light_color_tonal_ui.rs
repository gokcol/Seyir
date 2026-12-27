//! Optional tone tools share the live RGB histogram in both adjustment scopes.
use super::{
    Adjustments, Histogram,
    mapping::{Curve, Levels},
    palette,
};
use crate::{
    i18n::tr,
    theme,
    viewer::panel_ui::{ActionButton, Glyph},
};
use eframe::egui::{
    self, Color32, DragValue, Pos2, Rect, Response, RichText, Sense, Ui, pos2, vec2,
};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum View {
    #[default]
    Levels,
    Curves,
    Equalize,
}

#[derive(Default)]
pub(super) struct Editor {
    view: View,
    handle: usize,
    point: usize,
    dragging_point: bool,
}

impl Editor {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        histogram: Option<&Histogram>,
        values: &mut Adjustments,
        compact: bool,
    ) {
        ui.horizontal(|ui| {
            let (name, changed) = match self.view {
                View::Levels => ("Reset levels", !values.levels.is_identity()),
                View::Curves => ("Reset curve", !values.curve.is_identity()),
                View::Equalize => ("Reset equalization", values.equalize != 0),
            };
            let reset = ActionButton::new(Glyph::Refresh, name).compact(true);
            let available =
                ui.available_width() - reset.width(ui) - 3. * ui.spacing().item_spacing.x;
            let tabs = [
                (View::Levels, tr("Levels")),
                (View::Curves, tr("Curves")),
                (View::Equalize, tr("Equalize")),
            ];
            // Share spare space equally, but let longer translations take
            // some room from shorter ones before reducing the type size.
            ui.spacing_mut().button_padding.x = 3.;
            let widths = tabs.map(|(_, label)| {
                (ui.painter()
                    .layout_no_wrap(
                        label.into(),
                        egui::FontId::proportional(12.),
                        ui.visuals().text_color(),
                    )
                    .size()
                    .x
                    + 12.)
                    .max(56.)
            });
            let total = widths.iter().sum::<f32>();
            let spare = (available - total).max(0.) / 3.;
            for ((view, label), natural) in tabs.into_iter().zip(widths) {
                let width = natural * (available / total).min(1.) + spare;
                let size = theme::caption_size(ui, label, 12., width - 12.);
                if ui
                    .add_sized(
                        vec2(width, 27.),
                        egui::Button::new(RichText::new(label).size(size))
                            .selected(self.view == view)
                            .truncate(),
                    )
                    .on_hover_text(label)
                    .clicked()
                {
                    self.view = view;
                }
            }
            if ui.add_enabled(changed, reset).clicked() {
                match self.view {
                    View::Levels => values.levels = Levels::default(),
                    View::Curves => {
                        values.curve = Curve::default();
                        self.point = 0;
                    }
                    View::Equalize => values.equalize = 0,
                }
            }
        });
        ui.push_id(("histogram", self.view as u8), |ui| {
            let height = match self.view {
                View::Curves => {
                    if compact {
                        108.
                    } else {
                        140.
                    }
                }
                View::Levels => {
                    if compact {
                        79.
                    } else {
                        98.
                    }
                }
                View::Equalize => {
                    if compact {
                        59.
                    } else {
                        78.
                    }
                }
            };
            let sense = if self.view == View::Equalize {
                Sense::hover()
            } else {
                Sense::click_and_drag()
            };
            let (mut chart, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), sense);
            if self.view == View::Levels {
                chart.max.y -= 20.;
            }
            if let Some(hist) = histogram {
                hist.paint(ui, chart);
            } else {
                // Keep the controls stable while the preview worker is busy.
                ui.painter()
                    .rect_filled(chart, 8, Color32::from_rgb(23, 30, 43));
            }
            let plot = chart.shrink(6.);
            match self.view {
                View::Levels => self.levels(ui, plot, response, &mut values.levels),
                View::Curves => self.curves(ui, plot, response, &mut values.curve),
                View::Equalize => {
                    let hint = tr("Redistribute brightness to reveal detail in flat photos.");
                    response.on_hover_text(hint);
                    let mut strength = i32::from(values.equalize);
                    palette::control(ui, "Equalize", &mut strength, 0, None, false)
                        .on_hover_text(hint);
                    values.equalize = strength as u8;
                }
            }
        });
    }

    fn levels(&mut self, ui: &mut Ui, plot: Rect, response: Response, levels: &mut Levels) {
        let response = response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(tr("Drag the handles to set black, midtones and white."));
        let positions = |levels: Levels| {
            let black = f32::from(levels.black);
            let white = f32::from(levels.white);
            let mid = black + (white - black) * 0.5_f32.powf(f32::from(levels.gamma) / 100.);
            [black, mid, white].map(|v| plot.left() + v * plot.width() / 255.)
        };
        if (response.drag_started() || response.clicked())
            && let Some(start) = press(ui, &response)
        {
            let x = positions(*levels);
            self.handle = (0..3)
                .min_by(|&a, &b| (start.x - x[a]).abs().total_cmp(&(start.x - x[b]).abs()))
                .unwrap();
        }
        if (response.dragged() || response.drag_stopped() || response.clicked())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let code = ((pos.x - plot.left()) * 255. / plot.width()).clamp(0., 255.);
            match self.handle {
                0 => levels.black = (code.round() as u8).min(levels.white - 2),
                2 => levels.white = (code.round() as u8).max(levels.black + 2),
                _ => {
                    let t =
                        (code - f32::from(levels.black)) / f32::from(levels.white - levels.black);
                    levels.gamma = (-100. * t.clamp(0.03125, 1.).log2())
                        .round()
                        .clamp(10., 500.) as u16;
                }
            }
        }
        let y = plot.bottom() + 16.;
        let p = ui.painter();
        let mut rail = egui::Mesh::default();
        for (x, color) in [
            (plot.left(), Color32::BLACK),
            (plot.right(), Color32::WHITE),
        ] {
            rail.colored_vertex(pos2(x, y - 3.), color);
            rail.colored_vertex(pos2(x, y + 3.), color);
        }
        rail.add_triangle(0, 1, 2);
        rail.add_triangle(2, 1, 3);
        p.add(rail);
        for (i, x) in positions(*levels).into_iter().enumerate() {
            let accent = ui.visuals().selection.stroke.color;
            let active = response.dragged() && i == self.handle;
            if response.hovered() || response.dragged() {
                p.vline(
                    x,
                    plot.y_range(),
                    (1., Color32::from_white_alpha(if active { 240 } else { 90 })),
                );
            }
            let center = pos2(x, y);
            p.circle_filled(
                center,
                7.,
                if active {
                    accent
                } else {
                    ui.visuals().text_color()
                },
            );
            p.circle(
                center,
                5.5,
                Color32::from_gray([0, 128, 255][i]),
                (1., ui.visuals().window_fill),
            );
        }
        ui.columns(3, |cols| {
            let mut gamma = f32::from(levels.gamma) / 100.;
            number(
                &mut cols[0],
                "Black point",
                DragValue::new(&mut levels.black).range(0..=levels.white - 2),
                true,
            );
            if number(
                &mut cols[1],
                "Midtones",
                DragValue::new(&mut gamma)
                    .range(0.1..=5.)
                    .fixed_decimals(2)
                    .speed(0.01),
                true,
            ) {
                levels.gamma = (gamma * 100.).round() as u16;
            }
            number(
                &mut cols[2],
                "White point",
                DragValue::new(&mut levels.white).range(levels.black + 2..=255),
                true,
            );
        });
    }

    fn curves(&mut self, ui: &mut Ui, plot: Rect, response: Response, curve: &mut Curve) {
        let response = response
            .on_hover_cursor(egui::CursorIcon::Crosshair)
            .on_hover_text(tr(
                "Click to add a point. Drag to move it. Double-click to remove it.",
            ));
        let to_screen = |x: u8, y: f32| {
            plot.left_bottom() + vec2(f32::from(x) * plot.width(), -y * plot.height()) / 255.
        };
        let to_point = |pos: Pos2| {
            [
                ((pos.x - plot.left()) * 255. / plot.width()).round() as u8,
                ((plot.bottom() - pos.y) * 255. / plot.height()).round() as u8,
            ]
        };
        self.point = self.point.min(curve.points().len() - 1);
        if (response.clicked() || response.drag_started())
            && let Some(start) = press(ui, &response)
        {
            let distance = |p: &[u8; 2]| to_screen(p[0], f32::from(p[1])).distance(start);
            let near = curve
                .points()
                .iter()
                .enumerate()
                .filter(|(_, p)| distance(p) < if theme::touch(ui.ctx()) { 15. } else { 9. })
                .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
                .map(|(i, _)| i);
            let [x, y] = to_point(start);
            self.dragging_point = false;
            if response.double_clicked()
                && let Some(i) = near
            {
                curve.remove(i);
                self.point = i.min(curve.points().len() - 1);
            } else if let Some(i) = near.or_else(|| curve.insert(x, y)) {
                self.point = i;
                self.dragging_point = response.drag_started();
            }
        }
        if self.dragging_point
            && (response.dragged() || response.drag_stopped())
            && let Some(pos) = response.interact_pointer_pos()
        {
            let [x, y] = to_point(pos);
            curve.move_point(self.point, x, y);
        }
        let p = ui.painter();
        for i in 1..4 {
            p.hline(
                plot.x_range(),
                plot.top() + plot.height() * i as f32 / 4.,
                (1., Color32::from_white_alpha(34)),
            );
        }
        p.line_segment(
            [plot.left_bottom(), plot.right_top()],
            (1., Color32::from_white_alpha(90)),
        );
        let line = (0..=255)
            .map(|x| to_screen(x, curve.map(f32::from(x))))
            .collect();
        p.add(egui::Shape::line(line, (1.8, Color32::WHITE)));
        for (i, &[x, y]) in curve.points().iter().enumerate() {
            let pos = to_screen(x, f32::from(y));
            if i == self.point {
                p.circle_filled(pos, 6., ui.visuals().selection.stroke.color);
            }
            p.circle(pos, 4., ui.visuals().window_fill, (1.5, Color32::WHITE));
        }
        let interior = self.point != 0 && self.point + 1 < curve.points().len();
        let [mut x, mut y] = curve.points()[self.point];
        ui.horizontal(|ui| {
            let remove = ActionButton::new(Glyph::Trash, "Remove point").compact(true);
            let width = ui.available_width() - remove.width(ui) - ui.spacing().item_spacing.x;
            ui.allocate_ui(vec2(width, 0.), |ui| {
                ui.columns(2, |cols| {
                    number(&mut cols[0], "Input", DragValue::new(&mut x), interior);
                    number(&mut cols[1], "Output", DragValue::new(&mut y), true);
                });
            });
            curve.move_point(self.point, x, y);
            if ui.add_enabled(interior, remove).clicked() {
                curve.remove(self.point);
                self.point -= 1;
            }
        });
    }
}

fn press(ui: &Ui, response: &Response) -> Option<Pos2> {
    ui.input(|i| i.pointer.press_origin())
        .or_else(|| response.interact_pointer_pos())
}

fn number(ui: &mut Ui, name: &str, value: DragValue<'_>, enabled: bool) -> bool {
    ui.vertical_centered(|ui| {
        let title = tr(name);
        let size = theme::caption_size(ui, title, 11., ui.available_width());
        let label = ui
            .add(egui::Label::new(RichText::new(title).size(size).weak()).truncate())
            .on_hover_text(title);
        ui.add_enabled(enabled, value)
            .labelled_by(label.id)
            .changed()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crop::command_position;
    use egui::{Event, FullOutput};

    fn plot(out: &FullOutput) -> Rect {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == Color32::from_rgb(23, 30, 43) => {
                    Some(r.rect.shrink(6.))
                }
                _ => None,
            })
            .expect("histogram available")
    }

    fn command(out: &FullOutput, key: &str) -> Pos2 {
        command_position(out, tr(key)).unwrap_or_else(|| panic!("missing {key}"))
    }

    #[test]
    fn compact_tone_tool_names_fit_all_languages() {
        let ctx = egui::Context::default();
        theme::apply(&ctx, crate::layout::Layout::FloatingControls);
        for &language in crate::i18n::Language::ALL {
            language.activate();
            theme::install_ui_font(&ctx, false);
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(278., 310.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = vec2(4., 3.);
                            Editor::default().show(ui, None, &mut Adjustments::default(), true);
                            assert!(ui.min_rect().width() <= 279.);
                        });
                },
            );
            for s in &out.shapes {
                if let egui::Shape::Text(t) = &s.shape {
                    assert!(!t.galley.elided, "{language:?} {}", t.galley.text());
                }
            }
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn tone_graphs_allow_drag_edit_and_independent_reset_in_both_themes() {
        for (theme, width) in [(egui::Theme::Light, 278.), (egui::Theme::Dark, 344.)] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            theme::apply(&ctx, crate::layout::Layout::FloatingControls);
            ctx.set_theme(theme);
            let mut editor = Editor::default();
            let hist = Histogram::new(&image::RgbaImage::from_fn(256, 1, |x, _| {
                image::Rgba([x as u8, 42, 93, 255])
            }));
            let mut values = Adjustments {
                tint: 8,
                ..Default::default()
            };
            let original = values;
            let mut frame = |v: &mut Adjustments, events: Vec<Event>, ready: bool| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 320.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                editor.show(ui, ready.then_some(&hist), v, width < 310.);
                                assert!(ui.min_rect().width() <= width + 1., "{:?}", ui.min_rect());
                            });
                    },
                )
            };
            let pending = frame(&mut values, vec![], false);
            let mut out = frame(&mut values, vec![], true);
            assert_eq!(plot(&pending), plot(&out));
            let mut drag = |v: &mut Adjustments, from: Pos2, to: Pos2| {
                let press = |pos, pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                };
                frame(v, vec![Event::PointerMoved(from)], true);
                frame(v, vec![press(from, true)], true);
                frame(v, vec![Event::PointerMoved(to)], true);
                frame(v, vec![press(to, false)], true);
                frame(v, vec![], true)
            };
            let bounds = plot(&out);
            let handle = |v: f32| {
                pos2(
                    bounds.left() + bounds.width() * v / 255.,
                    bounds.bottom() + 16.,
                )
            };
            drag(&mut values, handle(0.), handle(20.));
            drag(&mut values, handle(255.), handle(220.));
            out = drag(&mut values, handle(120.), handle(70.));
            assert_eq!(
                values.levels,
                Levels {
                    black: 20,
                    gamma: 200,
                    white: 220
                }
            );
            let levels = values;
            let pos = command(&out, "Curves");
            out = drag(&mut values, pos, pos);
            assert_eq!(values, levels);
            let bounds = plot(&out);
            let point = |x: f32, y: f32| {
                bounds.left_bottom() + vec2(bounds.width() * x, -bounds.height() * y) / 255.
            };
            drag(&mut values, point(63., 85.), point(63., 85.));
            assert_eq!(values.curve.points()[1], [63, 85]);
            out = drag(&mut values, point(63., 85.), point(91., 125.));
            assert_eq!(values.curve.points()[1], [91, 125]);
            let pos = command(&out, "Remove point");
            drag(&mut values, pos, pos);
            assert_eq!(values, levels);
            out = drag(&mut values, point(178., 159.), point(178., 159.));
            let with_curve = values;
            let pos = command(&out, "Equalize");
            out = drag(&mut values, pos, pos);
            assert_eq!(values, with_curve);
            let slider = out
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, n)| n.role() == egui::accesskit::Role::Slider)
                .unwrap()
                .1
                .bounds()
                .unwrap();
            let center = pos2(
                (slider.x0 + slider.x1) as f32 / 2.,
                (slider.y0 + slider.y1) as f32 / 2.,
            );
            out = drag(&mut values, center, center);
            assert_eq!(values.equalize, 50);
            for (key, target) in [
                ("Reset equalization", with_curve),
                ("Curves", with_curve),
                ("Reset curve", levels),
                ("Levels", levels),
                ("Reset levels", original),
            ] {
                let pos = command(&out, key);
                out = drag(&mut values, pos, pos);
                assert_eq!(values, target, "after {key}");
            }
        }
    }
}
