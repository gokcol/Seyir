//! Lasso and pen tools for touch, mouse and trackpad. A finished drawing becomes an ordinary
//! transparent insert, so all the existing area transforms work on it.
use super::*;
use resvg::tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Transform};

#[derive(Clone, PartialEq)]
struct StrokePath {
    points: Vec<Pos2>,
    rgb: [u8; 3],
    width: f32,
}

#[derive(Clone, PartialEq)]
pub(super) struct Ink {
    strokes: Vec<StrokePath>,
    width: f32,
    rgb: [u8; 3],
    down: bool,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            strokes: vec![],
            width: 6.,
            rgb: [237, 79, 61],
            down: false,
        }
    }
}

impl Ink {
    pub(super) fn stroke_count(&self) -> usize {
        self.strokes.len()
    }

    pub(super) fn pending(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub(super) fn input(&mut self, ui: &egui::Ui, response: &egui::Response, image: Rect) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let (start, pos, held, cancel) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.multi_touch().is_some()
                    || i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Touch {
                                phase: egui::TouchPhase::Cancel,
                                ..
                            }
                        )
                    }),
            )
        });
        if cancel {
            if self.down {
                self.strokes.pop();
            }
            self.down = false;
            return;
        }
        if (response.drag_started_by(egui::PointerButton::Primary) || response.clicked())
            && let Some(p) = start.or(response.interact_pointer_pos())
        {
            self.strokes.push(StrokePath {
                points: vec![to_image(image, p)],
                rgb: self.rgb,
                width: self.width / image.size().min_elem().max(1.),
            });
            self.down = true;
        }
        if self.down
            && let Some(pos) = pos
            && let Some(stroke) = self.strokes.last_mut()
        {
            let p = to_image(image, pos);
            if ((p - *stroke.points.last().unwrap()) * image.size()).length_sq() >= 0.25 {
                stroke.points.push(p);
            }
        }
        if !held {
            self.down = false;
        }
    }

    pub(super) fn paint(&self, ui: &egui::Ui, image: Rect) {
        let painter = ui.painter().with_clip_rect(image);
        for stroke in &self.strokes {
            let width = stroke.width * image.size().min_elem();
            let [r, g, b] = stroke.rgb;
            let color = Color32::from_rgb(r, g, b);
            let points: Vec<_> = stroke
                .points
                .iter()
                .map(|p| image.min + p.to_vec2() * image.size())
                .collect();
            painter.circle_filled(points[0], width * 0.5, color);
            if points.len() > 1 {
                painter.circle_filled(*points.last().unwrap(), width * 0.5, color);
                painter.add(egui::Shape::line(points, Stroke::new(width, color)));
            }
        }
    }

    // Draw into a tightly cropped transparent bitmap, never onto the photo.
    fn rasterize(&self, size: [u32; 2]) -> Option<(Rect, image::RgbaImage)> {
        let dims = vec2(size[0] as f32, size[1] as f32);
        let mut bounds = Rect::NOTHING;
        for path in &self.strokes {
            let pad = path.width * dims.min_elem() * 0.5 + 1.;
            let rect = Rect::from_points(&path.points);
            bounds = bounds.union(
                Rect::from_min_max(
                    (rect.min.to_vec2() * dims).to_pos2(),
                    (rect.max.to_vec2() * dims).to_pos2(),
                )
                .expand(pad),
            );
        }
        if !bounds.is_positive() {
            return None;
        }
        let min = bounds.min.to_vec2().floor().max(Vec2::ZERO);
        let max = bounds.max.to_vec2().ceil().min(dims);
        let scale = (4096. / (max - min).max_elem()).min(1.);
        let span = ((max - min) * scale).round().max(Vec2::splat(1.));
        let mut bitmap = Pixmap::new(span.x as u32, span.y as u32)?;
        for path in &self.strokes {
            let mut brush = Paint::default();
            let [r, g, b] = path.rgb;
            brush.set_color_rgba8(r, g, b, 255);
            let mut builder = PathBuilder::new();
            let first = (path.points[0].to_vec2() * dims - min) * scale;
            builder.move_to(first.x, first.y);
            for p in &path.points[1..] {
                let q = (p.to_vec2() * dims - min) * scale;
                builder.line_to(q.x, q.y);
            }
            let width = (path.width * dims.min_elem() * scale).max(1.);
            if path.points.len() == 1 {
                let circle = PathBuilder::from_circle(first.x, first.y, width * 0.5)?;
                bitmap.fill_path(
                    &circle,
                    &brush,
                    resvg::tiny_skia::FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            } else {
                bitmap.stroke_path(
                    &builder.finish()?,
                    &brush,
                    &resvg::tiny_skia::Stroke {
                        width,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        let mut bytes = bitmap.take();
        for px in bytes.as_chunks_mut::<4>().0 {
            let a = u32::from(px[3]);
            if a != 0 && a != 255 {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Some((
            Rect::from_min_max((min / dims).to_pos2(), (max / dims).to_pos2()),
            image::RgbaImage::from_raw(span.x as u32, span.y as u32, bytes)?,
        ))
    }
}

impl CropSelection {
    pub(super) fn pen_controls(&mut self, ui: &mut egui::Ui) {
        let ink = self.ink.as_mut().unwrap();
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr("Draw"));
            ui.label(tr("Color"));
            crate::theme::color_picker(ui, &mut ink.rgb);
            let label = ui.label(tr("Brush size"));
            let pen = theme::adjustment_slider(
                ui,
                egui::Slider::new(&mut ink.width, 1.0..=48.0).step_by(1.),
                142.,
            )
            .labelled_by(label.id);
            if theme::repeat_click(ui, &pen) {
                ink.width = 6.;
            }
        });
    }

    pub(super) fn pen_actions(&mut self, ui: &mut egui::Ui, size: [u32; 2]) {
        let ready = self.ink.as_ref().unwrap().pending();
        let (accept, cancel) = self.draft_buttons(ui, Some("Undo stroke"), Some(ready), |_| {});
        if cancel {
            self.ink = None;
        } else if accept && let Some((rect, pixels)) = self.ink.as_ref().unwrap().rasterize(size) {
            self.ink = None;
            let target = &self.areas[self.active];
            if target.fixed() || target.effect.active() || target.effect.stacked() {
                self.add_area(false);
            }
            let area = &mut self.areas[self.active];
            area.effect = area.effect.fresh();
            area.effect.set_ink(ui.ctx(), pixels);
            area.rect = rect;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::touch_events::primary_touch,
        viewer::region_effect::{Mode, Shape},
    };
    use egui::{Event, TouchPhase};
    use image::{Rgba, RgbaImage};

    mod panel_tests {
        include!("layer_panel_tests.rs");
    }

    struct Editor {
        ctx: egui::Context,
        crop: CropSelection,
        screen: Vec2,
    }

    impl Editor {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut crop = CropSelection::new(0.);
            let src = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
            crop.set_effect(RegionEffect::new(&ctx, &src, 0., Mode::Fill).unwrap());
            Self {
                ctx,
                crop,
                // Keep a 1000-point canvas alongside the default dock.
                screen: vec2(1320., 760.),
            }
        }
        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.input(egui::RawInput {
                events,
                ..Default::default()
            })
        }
        fn input(&mut self, input: egui::RawInput) -> egui::FullOutput {
            self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
                    ..input
                },
                |ctx| {
                    let result = self
                        .crop
                        .show(ctx, egui::TextureId::Managed(12345), [400, 300]);
                    assert!(
                        result.is_none(),
                        "unexpected {result:?} at {:?}",
                        ctx.input(|i| i.pointer.latest_pos())
                    );
                },
            )
        }
        fn photo(&mut self) -> Rect {
            self.frame(vec![])
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                        Some(m.calc_bounds())
                    }
                    _ => None,
                })
                .unwrap()
        }

        // The fitted photo may have space above/below it after docking.
        fn canvas_bounds(&self) -> Rect {
            use egui::containers::panel::PanelState;
            let bottom = PanelState::load(&self.ctx, "area-actions".into())
                .unwrap()
                .rect
                .top();
            let right = PanelState::load(&self.ctx, "adjustment-inventory".into())
                .map_or(self.screen.x, |s| s.rect.left());
            Rect::from_min_max(Pos2::ZERO, pos2(right, bottom))
        }

        fn label(&mut self, name: &str) -> Option<Pos2> {
            self.frame(vec![]);
            let out = self.frame(vec![]);
            command_position(&out, name).or_else(|| {
                // Match a foreground control before its description in the dock.
                out.shapes.into_iter().rev().find_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == name => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
            })
        }
        // The inventory also contains Undo and Redo (disabled while drawing).
        // "Cancel" and "Undo" even share a translation in some languages.
        fn tap_footer(&mut self, name: &str) {
            self.frame(vec![]);
            let out = self.frame(vec![]);
            let panel = egui::containers::panel::PanelState::load(&self.ctx, "area-actions".into())
                .unwrap()
                .rect;
            let point = command_position_in(&out, name, panel)
                .unwrap_or_else(|| panic!("Missing {name} in footer"));
            self.trace(&[point]);
        }
        fn tap_panel_item(&mut self, name: &str) {
            self.frame(vec![]);
            for delta in [0., 55., -45.] {
                for _ in 0..if delta == 0. { 1 } else { 18 } {
                    let panel = egui::AreaState::load(&self.ctx, "area-tool-panel".into())
                        .unwrap()
                        .rect();
                    let out = if delta == 0. {
                        self.frame(vec![])
                    } else {
                        self.scroll_panel(panel, delta)
                    };
                    if let Some(p) = command_position_in(&out, name, panel.shrink(17.)) {
                        let top = command_position_in(&out, "Selected Area", panel)
                            .or_else(|| command_position_in(&out, "Close tool panel", panel));
                        if top.is_none_or(|t| p.y > t.y + 30.) {
                            self.trace(&[p]);
                            return;
                        }
                    }
                }
            }
            panic!("missing {name} in scrolling panel at {:?}", self.screen);
        }
        fn choose_grouped(&mut self, group: &str, label: &str) {
            let header = format!("{group} ▾");
            if self.label(&format!("{group} ▴")).is_none() {
                self.tap_panel_item(&header);
            }
            self.tap_panel_item(label);
        }
        fn tap(&mut self, name: &str) {
            let p = self.label(name).unwrap_or_else(|| panic!("Missing {name}"));
            for phase in [TouchPhase::Start, TouchPhase::End] {
                self.frame(primary_touch(phase, p));
            }
        }
        fn scroll_panel(&mut self, panel: Rect, delta: f32) -> egui::FullOutput {
            // Small trackpad events scroll immediately, without wheel inertia.
            let mut events = vec![Event::PointerMoved(panel.center_bottom() - vec2(0., 30.))];
            events.extend((0..5).map(|_| Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., delta / 5.),
                modifiers: egui::Modifiers::NONE,
            }));
            self.frame(events);
            self.frame(vec![])
        }
        fn trace(&mut self, points: &[Pos2]) {
            self.frame(primary_touch(TouchPhase::Start, points[0]));
            for p in &points[1..] {
                self.frame(primary_touch(TouchPhase::Move, *p));
            }
            self.frame(primary_touch(TouchPhase::End, *points.last().unwrap()));
        }
    }

    #[test]
    fn applied_adjustments_follow_render_order_and_can_be_revisited_without_an_edit() {
        for dark in [false, true] {
            let mut ed = Editor::new();
            ed.ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let first = &mut ed.crop.areas[0];
            first.name = "Sky".into();
            first.effect.add_step(&ed.ctx, Mode::Blur);
            first.effect.add_step(&ed.ctx, Mode::Mono);
            ed.crop.add_area(false);
            ed.crop.areas[1].effect.quick_tool(&ed.ctx, Mode::Pixelate);
            ed.crop.areas[1].visible = false;
            ed.crop.photo_crop = Some(Rect::from_min_max(pos2(0.1, 0.1), pos2(0.9, 0.9)));
            ed.crop.reopen_adjustments();
            let source = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
            let expected = ed.crop.apply_areas(source.clone());
            let mut top = 0.;
            for label in [
                "1. Solid Fill",
                "2. Blur",
                "3. Black & White",
                "4. Pixelate",
                "5. Crop Image",
            ] {
                let p = ed.label(label).unwrap_or_else(|| panic!("missing {label}"));
                assert!(p.x > 700. && p.y > top);
                top = p.y;
            }
            ed.tap("2. Blur");
            assert_eq!(ed.crop.active, 0);
            assert!(ed.crop.areas[0].effect.mode() == Mode::Blur);
            assert!(ed.crop.toolbar.settings_open());
            assert_eq!(ed.crop.changed_since_apply(), Some(false));
            assert_eq!(ed.crop.apply_areas(source.clone()), expected);
            ed.tap("Hide adjustments");
            assert!(ed.label("2. Blur").is_none());
            ed.screen = vec2(640., 500.);
            ed.tap("Applied adjustments");
            ed.tap("4. Pixelate");
            assert_eq!(ed.crop.active, 1);
            assert!(!ed.crop.areas[1].visible);
            assert_eq!(ed.crop.changed_since_apply(), Some(false));
            assert_eq!(ed.crop.apply_areas(source), expected);
        }
    }

    #[test]
    fn grouped_adjustments_fit_the_narrowest_dock_and_keep_both_targets_clickable() {
        use egui::containers::panel::PanelState;
        for dark in [false, true] {
            let mut ed = Editor::new();
            ed.ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            ed.screen = vec2(860., 760.);
            let dock = egui::Id::new("adjustment-inventory");
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(212., 760.));
            ed.ctx
                .data_mut(|d| d.insert_persisted(dock, PanelState { rect }));
            ed.crop.areas[0].effect.quick_tool(&ed.ctx, Mode::Blur);
            ed.crop.start_full(false);
            ed.crop.add_area(false);
            ed.crop.areas[1].effect.quick_tool(&ed.ctx, Mode::Sharpen);
            ed.crop.areas[1].effect.shape = Shape::Ellipse;
            for name in ["Calico", "Calico with an exceptionally long selection name"] {
                ed.crop.areas[1].name = name.into();
                ed.crop.reopen_adjustments();
                ed.frame(vec![]);
                let out = ed.frame(vec![]);
                let panel = PanelState::load(&ed.ctx, dock).unwrap().rect;
                // SidePanel adds its frame stroke outside the minimum width.
                let border = ed.ctx.style().visuals.window_stroke.width;
                assert!(
                    panel.width() <= rect.width() + 2. * border,
                    "dock {panel:?} for {name}"
                );
                let text = |label: &str| {
                    out.shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t)
                                if panel.contains(t.pos) && t.galley.text() == label =>
                            {
                                Some(t)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {label} in dock"))
                };
                let full = text("Full Image");
                let local = text("Selected Area 1");
                let blue = full.galley.job.sections[0].format.color;
                let amber = local.galley.job.sections[0].format.color;
                assert!(blue.b() > blue.r() && amber.r() > amber.b());
                assert!(!full.galley.elided && !local.galley.elided);
                let subtitle = format!("{name} · Ellipse");
                assert_eq!(text(&subtitle).galley.elided, name != "Calico");
                let mut bottom = panel.top();
                for label in [
                    "Full Image",
                    "Blur",
                    "Selected Area 1",
                    subtitle.as_str(),
                    "Sharpen",
                ] {
                    let t = text(label);
                    let bounds = Rect::from_min_size(t.pos, t.galley.size());
                    assert!(
                        bounds.top() >= bottom && panel.contains_rect(bounds),
                        "{label}"
                    );
                    bottom = bounds.bottom();
                }
                ed.tap("1. Blur");
                assert!(ed.crop.full_image());
                ed.tap("2. Sharpen");
                assert_eq!(ed.crop.active, 1);
                assert_eq!(ed.crop.changed_since_apply(), Some(false));
            }
        }
    }

    fn inventory_sample() -> Editor {
        let mut ed = Editor::new();
        ed.crop.areas[0].effect.quick_tool(&ed.ctx, Mode::Blur);
        ed.crop.areas[0].effect.add_step(&ed.ctx, Mode::Mono);
        ed.crop.start_full(false);
        ed.crop.add_area(false);
        let local = &mut ed.crop.areas[1];
        local.effect.quick_tool(&ed.ctx, Mode::Fill);
        local.effect.add_step(&ed.ctx, Mode::Mono);
        local.effect.shape = Shape::Ellipse;
        local.locked = true;
        ed.crop.reopen_adjustments();
        ed
    }

    #[test]
    fn inventory_is_live_from_the_first_full_and_local_adjustments() {
        let mut ed = Editor::new();
        let image = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
        ed.crop
            .set_effect(RegionEffect::new(&ed.ctx, &image, 0., Mode::Select).unwrap());
        ed.crop.start_full(false);
        assert!(ed.label("No adjustments yet").is_none());
        assert!(ed.label("Float panel").is_none());
        assert!(!ed.crop.reopened() && !ed.crop.can_step_area(false));
        ed.tap("Blur");
        assert!(ed.label("1. Blur").is_some());
        assert!(ed.label("Float panel").is_some());
        let photo = ed.photo();
        ed.tap("Adjust");
        ed.tap("Selected Area");
        assert!(!ed.crop.full_image());
        assert!(ed.label("No adjustments yet").is_some());
        ed.tap("Pixelate");
        assert!(ed.label("2. Pixelate").is_some());
        assert_eq!(ed.photo(), photo);
        ed.tap("1. Blur");
        assert!(ed.crop.full_image());
        ed.tap("2. Pixelate");
        assert!(!ed.crop.full_image() && !ed.crop.reopened());
        ed.tap("Hide adjustments");
        ed.tap("Adjust");
        assert!(ed.label("2. Pixelate").is_none());
        ed.tap("Applied adjustments");
        assert!(ed.label("2. Pixelate").is_some());
    }

    #[test]
    fn inventory_detaches_by_drag_and_pins_without_changing_the_selection() {
        use egui::containers::panel::PanelState;
        for touch in [false, true] {
            let mut ed = Editor::new();
            ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), touch));
            let title = ed.label("Applied adjustments").unwrap();
            let dock = PanelState::load(&ed.ctx, "adjustment-inventory".into())
                .unwrap()
                .rect;
            let before = ed.crop.areas[0].clone();
            let start = dock.min + vec2(52., 26.);
            let delta = vec2(-560., 111.);
            let drag = |ed: &mut Editor, p: Pos2, d: Vec2| {
                let points = [p, p + d * 0.5, p + d];
                if touch {
                    ed.trace(&points);
                } else {
                    let button = |pos, pressed| Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        modifiers: egui::Modifiers::NONE,
                    };
                    ed.frame(vec![Event::PointerMoved(p), button(p, true)]);
                    ed.frame(vec![Event::PointerMoved(points[1])]);
                    ed.frame(vec![Event::PointerMoved(points[2])]);
                    ed.frame(vec![button(points[2], false)]);
                }
                ed.frame(vec![]);
                ed.frame(vec![]);
                egui::AreaState::load(&ed.ctx, "floating-adjustments".into())
                    .unwrap()
                    .rect()
            };
            let moved = drag(&mut ed, start, delta);
            assert!(
                moved.min.distance(dock.min + delta) < 2.,
                "dock={dock:?} moved={moved:?}"
            );
            assert!(moved.contains(ed.label("1. Solid Fill").unwrap()));
            assert!(moved.contains(ed.label("Pin panel to the right").unwrap()));
            let delta = vec2(-125., -50.);
            let again = drag(&mut ed, moved.min + vec2(18., 26.), delta);
            assert!(
                again.min.distance(moved.min + delta) < 2.,
                "moved={moved:?} again={again:?}"
            );
            ed.tap("Pin panel to the right");
            assert!(dock.contains(ed.label("Float panel").unwrap()));
            assert_eq!(ed.label("Applied adjustments"), Some(title));
            ed.tap("Float panel");
            assert!(ed.label("Pin panel to the right").is_some());
            ed.tap("Pin panel to the right");
            assert!(ed.label("Float panel").is_some());
            assert!(!ed.crop.can_step_area(false));
            assert_eq!(ed.crop.areas[0].rect, before.rect);
            assert!(ed.crop.areas[0].effect.same_edit(&before.effect));
        }
    }

    #[test]
    fn floating_adjustments_leave_the_full_image_tools_accessible() {
        for visuals in [egui::Visuals::light(), egui::Visuals::dark()] {
            let mut ed = inventory_sample();
            ed.ctx.set_visuals(visuals);
            ed.tap("Float panel");
            ed.tap("1. Blur");
            for width in [1320., 1080.] {
                ed.screen = vec2(width, 760.);
                for _ in 0..3 {
                    ed.frame(vec![]);
                }
                let rect = |name: &'static str| {
                    egui::AreaState::load(&ed.ctx, name.into()).unwrap().rect()
                };
                let list = rect("floating-adjustments");
                let tools = rect("area-tool-panel");
                let bar = rect("area-context-tools");
                assert!(
                    !list.intersects(tools) && !list.intersects(bar) && !tools.intersects(bar),
                    "{width}: {list:?} {tools:?} {bar:?}"
                );
            }
        }
    }

    #[test]
    fn inventory_floating_list_keeps_its_position_and_edits_after_resizing() {
        let mut ed = inventory_sample();
        let floating = |ed: &mut Editor| {
            ed.frame(vec![]);
            ed.frame(vec![]);
            egui::AreaState::load(&ed.ctx, "floating-adjustments".into())
                .unwrap()
                .rect()
        };
        ed.tap("Float panel");
        let original = floating(&mut ed);
        ed.tap("1. Blur");
        assert!(ed.crop.full_image());
        ed.tap("3. Solid Fill");
        assert_eq!(ed.crop.active, 1);
        ed.tap("Move down · 3. Solid Fill");
        assert!(ed.label("4. Solid Fill").is_some());
        ed.tap("Undo");
        assert_eq!(ed.crop.changed_since_apply(), Some(false));
        ed.tap("Hide adjustments");
        assert!(ed.label("1. Blur").is_none());
        ed.tap("Applied adjustments");
        assert_eq!(floating(&mut ed), original);
        ed.screen = vec2(880., 510.);
        let small = floating(&mut ed);
        let bottom = egui::containers::panel::PanelState::load(&ed.ctx, "area-actions".into())
            .unwrap()
            .rect
            .top();
        assert!(Rect::from_min_max(Pos2::ZERO, pos2(ed.screen.x, bottom)).contains_rect(small));
        assert!(small.contains(ed.label("Pin panel to the right").unwrap()));
        assert!(!small.contains(ed.label("Close").unwrap()));
        ed.screen = vec2(680., 510.);
        assert!(ed.label("1. Blur").is_none());
        ed.tap("Applied adjustments");
        ed.tap("1. Blur");
        assert!(ed.crop.full_image());
        ed.screen = vec2(1320., 760.);
        assert_eq!(floating(&mut ed), original);
        ed.tap("Pin panel to the right");
        assert!(ed.label("Float panel").is_some());
        assert_eq!(ed.crop.changed_since_apply(), Some(false));
    }

    #[test]
    fn eye_click_is_undoable_and_a_hold_is_only_a_preview() {
        let mut ed = inventory_sample();
        let key = "Disable adjustment · 1. Blur";
        let point = ed.label(key).unwrap();
        ed.frame(primary_touch(TouchPhase::Start, point));
        ed.input(egui::RawInput {
            time: Some(ed.ctx.input(|i| i.time) + 0.4),
            ..Default::default()
        });
        assert!(!ed.crop.areas[0].effect.step_hidden(0));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while ed.crop.peek_texture(&ed.ctx, false).is_none() {
            assert!(
                std::time::Instant::now() < deadline,
                "held eye must preview"
            );
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        ed.frame(primary_touch(TouchPhase::End, point));
        assert!(ed.crop.peek_texture(&ed.ctx, false).is_none());
        assert!(!ed.crop.areas[0].effect.step_hidden(0));
        ed.tap(key);
        assert!(ed.crop.areas[0].effect.step_hidden(0));
        ed.tap_footer("Undo");
        assert!(!ed.crop.areas[0].effect.step_hidden(0));
        ed.tap("Disable adjustment · Full Image");
        assert!(!ed.crop.areas[0].visible && ed.crop.areas[1].visible);
    }

    #[test]
    fn inventory_heading_controls_work_independently_of_the_editor_controls() {
        use egui::containers::panel::PanelState;
        let mut ed = inventory_sample();
        ed.screen = vec2(1200., 800.);
        ed.crop.areas[1].name = "Calico".into();
        ed.frame(vec![]);
        let out = ed.frame(vec![]);
        let panel = PanelState::load(&ed.ctx, "adjustment-inventory".into())
            .unwrap()
            .rect;
        for label in ["Calico · Ellipse", "Locked", "Up", "Down", "Delete"] {
            let count = out
                .shapes
                .iter()
                .filter(|s| {
                    matches!(&s.shape,
                        egui::Shape::Text(t) if panel.contains(t.pos) && t.galley.text() == label
                    )
                })
                .count();
            assert_eq!(count, 1, "expected a single {label} in the dock");
        }
        // The bottom strip has its own Undo and Redo. Hit the dock buttons.
        let tap_dock = |ed: &mut Editor, label: &str| {
            let out = ed.frame(vec![]);
            let p = command_position_in(&out, label, panel)
                .unwrap_or_else(|| panic!("missing {label} in dock"));
            for phase in [TouchPhase::Start, TouchPhase::End] {
                ed.frame(primary_touch(phase, p));
            }
        };
        tap_dock(&mut ed, "Unlock Area");
        assert!(!ed.crop.areas[1].locked);
        tap_dock(&mut ed, "Undo");
        assert!(ed.crop.areas[1].locked);
        tap_dock(&mut ed, "Redo");
        assert!(!ed.crop.areas[1].locked);
        tap_dock(&mut ed, "Hide adjustments");
        assert!(ed.label("1. Blur").is_none());
    }

    #[test]
    fn inventory_localized_touch_controls_stay_inside_the_narrow_dock() {
        use crate::i18n::Language;
        use egui::containers::panel::PanelState;
        let mut ed = inventory_sample();
        let previous = crate::i18n::current();
        let dock = egui::Id::new("adjustment-inventory");
        let rect = Rect::from_min_size(pos2(ed.screen.x - 212., 0.), vec2(212., 760.));
        ed.ctx.data_mut(|d| {
            d.insert_persisted(dock, PanelState { rect });
            d.insert_temp("touch-ui".into(), true);
        });
        ed.crop.areas[1].visible = false;
        for &lang in Language::ALL {
            lang.activate();
            let out = ed.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, ed.screen)),
                    ..Default::default()
                },
                |ctx| {
                    ed.crop.inventory_panel(ctx, false);
                },
            );
            let panel = PanelState::load(&ed.ctx, dock).unwrap().rect;
            assert!(
                panel.width() <= 214.,
                "{lang:?} expanded the dock to {panel:?}"
            );
            for key in [
                "Float panel",
                "Hide adjustments",
                "Unlock Area",
                "Move up",
                "Delete",
            ] {
                let label = if matches!(key, "Move up" | "Delete") {
                    format!("{} · 4. {}", tr(key), tr("Black & White"))
                } else {
                    tr(key).to_string()
                };
                let pos = command_position(&out, &label)
                    .unwrap_or_else(|| panic!("missing {label} for {lang:?}"));
                assert!(
                    panel.shrink(19.).contains(pos),
                    "{lang:?} clipped {key} at {pos:?}"
                );
            }
        }
        previous.activate();
    }

    #[test]
    fn inventory_actions_are_scoped_undoable_and_do_not_unlock_positions() {
        let mut ed = inventory_sample();
        let local = ed.crop.areas[1].clone();
        let global = ed.crop.areas[0].clone();
        let base = RgbaImage::from_pixel(400, 300, Rgba([201, 34, 102, 255]));
        let before = ed.crop.apply_areas(base.clone());
        ed.tap("Move up · 4. Black & White");
        assert!(ed.crop.areas[0].effect.same_edit(&global.effect));
        assert!(ed.crop.areas[1].locked);
        assert_eq!(ed.crop.areas[1].rect, local.rect);
        assert!(ed.crop.areas[1].effect.shape == Shape::Ellipse);
        assert!(ed.label("3. Black & White").is_some());
        let after = ed.crop.apply_areas(base.clone());
        assert_ne!(before, after);
        assert_eq!(before[(0, 0)], after[(0, 0)]);
        ed.tap("Undo");
        assert_eq!(ed.crop.apply_areas(base.clone()), before);
        ed.tap("Redo");
        assert_eq!(ed.crop.apply_areas(base), after);
        ed.tap("Move down · 3. Black & White");
        assert_eq!(ed.crop.changed_since_apply(), Some(false));
        ed.tap("Unlock Area");
        assert!(!ed.crop.areas[1].locked);
        ed.tap("Lock Area");
        assert!(ed.crop.areas[1].locked);
        ed.tap("1. Blur");
        ed.tap("Move down · 1. Blur");
        assert!(ed.label("2. Blur").is_some());
        ed.tap("Delete · 2. Blur");
        assert!(!ed.crop.areas[0].effect.stacked());
        assert!(ed.crop.areas[1].effect.same_edit(&local.effect));
        assert!(ed.label("2. Solid Fill").is_some());
        ed.tap("Undo");
        assert!(ed.crop.areas[0].effect.stacked());
        assert!(ed.crop.areas[0].full && ed.crop.areas[0].locked);
    }

    #[test]
    fn inventory_context_targets_the_pressed_step_in_the_dock_and_small_popup() {
        for compact in [false, true] {
            let mut ed = inventory_sample();
            if compact {
                ed.screen = vec2(690., 820.);
                ed.tap("Applied adjustments");
            }
            let anchor = ed.label("1. Blur").unwrap();
            ed.right_click(anchor);
            assert!(ed.label("Move down").is_some());
            assert_eq!(ed.crop.changed_since_apply(), Some(false));
            assert_eq!(ed.crop.active, 1);
            ed.tap("Move down");
            assert!(ed.crop.full_image());
            assert!(ed.crop.areas[0].effect.inventory().nth(1).unwrap().1 == Mode::Blur);
            assert!(ed.crop.areas[1].effect.inventory().next().unwrap().1 == Mode::Fill);
            ed.tap("Undo");
            assert_eq!(ed.crop.changed_since_apply(), Some(false));
        }
    }

    #[test]
    fn inventory_menu_unlocks_or_removes_only_the_requested_local_step() {
        let mut ed = inventory_sample();
        ed.tap("1. Blur");
        let local = ed.crop.areas[1].clone();
        let global = ed.crop.areas[0].clone();
        // Click the menu text, not the identically named strip/header icons.
        let menu = |ed: &mut Editor, row, command| {
            let anchor = ed.label(row).unwrap();
            ed.right_click(anchor);
            let out = ed.frame(vec![]);
            let p = out
                .shapes
                .iter()
                .rev()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == command => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing menu command {command}"));
            for phase in [TouchPhase::Start, TouchPhase::End] {
                ed.frame(primary_touch(phase, p));
            }
        };
        menu(&mut ed, "3. Solid Fill", "Unlock Area");
        assert!(!ed.crop.areas[1].locked);
        assert!(ed.crop.full_image());
        ed.tap("Undo");
        assert!(ed.crop.areas[1].locked);
        menu(&mut ed, "4. Black & White", "Delete");
        assert!(ed.crop.areas[1].effect.mode() == Mode::Fill);
        assert!(!ed.crop.areas[1].effect.stacked());
        menu(&mut ed, "3. Solid Fill", "Delete");
        assert!(ed.crop.areas[1].effect.inventory().next().is_none());
        assert!(ed.label("No adjustments yet").is_some());
        assert!(ed.label("Unlock Area").is_some());
        assert_eq!(ed.crop.areas[1].rect, local.rect);
        assert!(ed.crop.areas[0].effect.same_edit(&global.effect));
        ed.tap("Undo");
        ed.tap("Undo");
        assert!(ed.crop.areas[1].effect.same_edit(&local.effect));
        assert_eq!(ed.crop.changed_since_apply(), Some(false));
    }

    #[test]
    fn inventory_touch_hold_allows_local_actions_but_scrolling_does_not() {
        use crate::canvas::touch_events::touch;
        for raw in [false, true] {
            let mut ed = inventory_sample();
            ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
            let anchor = ed.label("3. Solid Fill").unwrap();
            let wait = |ed: &mut Editor| {
                ed.input(egui::RawInput {
                    time: Some(ed.ctx.input(|i| i.time) + 0.7),
                    ..Default::default()
                });
            };
            let events = |phase, p| {
                if raw {
                    vec![touch(1, phase, p)]
                } else {
                    primary_touch(phase, p)
                }
            };
            let end = anchor + vec2(0., 38.);
            ed.frame(events(TouchPhase::Start, anchor));
            ed.frame(events(TouchPhase::Move, end));
            wait(&mut ed);
            ed.frame(events(TouchPhase::End, end));
            assert!(!egui::Popup::is_any_open(&ed.ctx));
            ed.frame(events(TouchPhase::Start, anchor));
            wait(&mut ed);
            assert!(
                egui::Popup::is_any_open(&ed.ctx),
                "during hold raw={raw} anchor={anchor:?}"
            );
            ed.frame(events(TouchPhase::End, anchor));
            assert!(egui::Popup::is_any_open(&ed.ctx), "after release raw={raw}");
            assert_eq!(ed.crop.changed_since_apply(), Some(false));
            ed.tap("Move down");
            assert!(ed.crop.areas[1].locked);
            assert!(ed.label("4. Solid Fill").is_some());
            assert!(!egui::Popup::is_any_open(&ed.ctx));
        }
    }

    impl Editor {
        fn right_click(&mut self, pos: Pos2) {
            self.frame(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            self.frame(vec![]);
        }

        fn tap_transfer(&mut self, name: &str, expected: CropAction) {
            let p = self.label(name).unwrap_or_else(|| panic!("Missing {name}"));
            self.frame(primary_touch(TouchPhase::Start, p));
            let mut result = None;
            let _ = self.ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
                    events: primary_touch(TouchPhase::End, p),
                    ..Default::default()
                },
                |ctx| {
                    result =
                        result.or(self
                            .crop
                            .show(ctx, egui::TextureId::Managed(12345), [400, 300]))
                },
            );
            assert_eq!(result, Some(expected), "{name}");
            assert!(!egui::Popup::is_any_open(&self.ctx));
        }
    }

    #[test]
    fn zoom_to_selection_restores_panned_view_without_editing_or_covering_work() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.46, 0.51), vec2(0.16, 0.2));
            ed.crop.areas[0].effect.rotation = 28.;
            ed.frame(vec![]);
            let bounds = ed.crop.areas[0].world_bounds([400, 300]);
            let fit = ed.photo();
            let anchor = fit.center() + vec2(-30., 0.);
            ed.frame(vec![
                Event::PointerMoved(anchor),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., 180.),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let enlarged = ed.photo();
            assert!(enlarged.width() > fit.width());
            assert!(to_image(enlarged, anchor).distance(to_image(fit, anchor)) < 0.0001);
            let delta = vec2(38., -25.);
            let middle = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            ed.frame(vec![middle(anchor, true)]);
            ed.frame(vec![Event::PointerMoved(anchor + delta)]);
            ed.frame(vec![middle(anchor + delta, false)]);
            let panned = ed.photo();
            assert!(panned.center().distance(enlarged.center() + delta) < 0.1);
            let double_tap = |ed: &mut Editor, pos| {
                for _ in 0..2 {
                    ed.frame(primary_touch(TouchPhase::Start, pos));
                    ed.frame(primary_touch(TouchPhase::End, pos));
                }
            };
            double_tap(&mut ed, from_image(panned, bounds).center());
            let focused = ed.photo();
            let work = from_image(focused, bounds);
            assert!(focused.width() > panned.width());
            assert!(!work.contains(ed.label("Highlight Selection").unwrap()));
            assert!(Rect::from_min_size(Pos2::ZERO, ed.screen).contains_rect(work));
            double_tap(&mut ed, work.center());
            assert_eq!(panned, ed.photo());
            assert_eq!(bounds, ed.crop.areas[0].world_bounds([400, 300]));
            assert!(!ed.crop.can_step_area(false));
        }
    }

    #[test]
    fn keyboard_zoom_and_space_pan_keep_the_selection_unchanged() {
        use egui::Key;
        let mut ed = Editor::new();
        ed.crop.toolbar.close_panel();
        ed.frame(vec![]);
        let fit = ed.photo();
        let key = |key, pressed| Event::Key {
            key,
            pressed,
            modifiers: egui::Modifiers::NONE,
            physical_key: None,
            repeat: false,
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
            pressed,
        };
        for _ in 0..3 {
            ed.frame(vec![key(Key::Plus, true), key(Key::Plus, false)]);
        }
        let before = ed.photo();
        assert!(before.width() > fit.width() * 1.7);
        let p = before.center();
        let delta = vec2(60., -40.);
        ed.frame(vec![Event::PointerMoved(p), key(Key::Space, true)]);
        ed.frame(vec![button(p, true)]);
        ed.frame(vec![Event::PointerMoved(p + delta)]);
        ed.frame(vec![key(Key::Space, false), button(p + delta, false)]);
        assert!(ed.photo().center().distance(p + delta) < 0.1);
        ed.frame(vec![key(Key::Minus, true), key(Key::Minus, false)]);
        assert!(ed.photo().width() < before.width());
        ed.frame(vec![key(Key::Num0, true), key(Key::Num0, false)]);
        assert_eq!(ed.photo(), fit);
        assert_eq!(ed.crop.areas[0].rect, CropSelection::default_area());
        assert!(!ed.crop.can_step_area(false));
    }

    #[test]
    fn zoomed_selection_moves_in_photo_coordinates_and_restores_from_context_menu() {
        let mut ed = Editor::new();
        ed.crop.toolbar.close_panel();
        ed.frame(vec![]);
        let original = ed.crop.areas[0].rect;
        let fit = ed.photo();
        ed.right_click(fit.center());
        ed.tap("Zoom to Selection");
        let zoomed = ed.photo();
        assert!(zoomed.width() > fit.width());
        let p = from_image(zoomed, original).center();
        let delta = vec2(0.048, 0.053);
        ed.trace(&[p, p + zoomed.size() * delta]);
        let moved = ed.crop.areas[0].rect;
        assert!(moved.min.distance(original.min + delta) < 0.0001);
        ed.right_click(from_image(zoomed, moved).center());
        ed.tap("Restore View");
        assert_eq!(fit, ed.photo());
        assert_eq!(ed.crop.areas[0].rect, moved);
        ed.crop.step_area(&ed.ctx, false);
        assert_eq!(ed.crop.areas[0].rect, original);
        assert!(!ed.crop.can_step_area(false));
    }

    #[test]
    fn edit_area_pinch_zooms_in_place_without_drawing_or_triggering_long_press() {
        use crate::canvas::touch_events::touch;
        let mut ed = Editor::new();
        ed.frame(vec![]);
        let fit = ed.photo();
        let p = fit.center();
        let distance = vec2(40., 0.);
        ed.frame(primary_touch(TouchPhase::Start, p - distance));
        ed.frame(vec![touch(2, TouchPhase::Start, p + distance)]);
        let mut events = primary_touch(TouchPhase::Move, p - distance * 2.);
        events.push(touch(2, TouchPhase::Move, p + distance * 2.));
        ed.frame(events);
        ed.frame(vec![touch(2, TouchPhase::End, p + distance * 2.)]);
        ed.frame(primary_touch(TouchPhase::End, p - distance * 2.));
        let photo = ed.photo();
        assert!((photo.width() - fit.width() * 2.).abs() < 0.5);
        assert!(photo.center().distance(p) < 0.1);
        assert_eq!(ed.crop.areas[0].rect, CropSelection::default_area());
        assert!(!ed.crop.can_step_area(false));
        assert!(!egui::Popup::is_any_open(&ed.ctx));
    }

    #[test]
    fn lock_area_prevents_touch_drag_resize_rotation_and_allows_unlock_and_history() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.frame(vec![]);
            let photo = ed.photo();
            let original = ed.crop.areas[0].rect;
            let (_, knob) = ed.crop.areas[0].knob(photo, [400, 300]);
            ed.right_click(photo.center());
            ed.tap("Lock Area");
            assert!(ed.crop.areas[0].locked);
            assert!(ed.crop.can_extract());
            for pos in [
                photo.center(),
                from_image(photo, original).right_bottom(),
                knob,
            ] {
                ed.trace(&[pos, pos + vec2(28., 19.), pos + vec2(52., 28.)]);
                assert_eq!(ed.crop.areas[0].rect, original);
                assert_eq!(ed.crop.areas[0].effect.rotation, 0.);
            }
            ed.crop.step_area(&ed.ctx, false);
            assert!(!ed.crop.areas[0].locked);
            ed.crop.step_area(&ed.ctx, true);
            assert!(ed.crop.areas[0].locked);
            ed.right_click(photo.center());
            ed.tap("Unlock Area");
            assert!(!ed.crop.areas[0].locked);
            ed.trace(&[photo.center(), photo.center() + vec2(50., 25.)]);
            assert_ne!(ed.crop.areas[0].rect, original);
        }
    }

    #[test]
    fn drag_reaches_unlocked_area_under_locked_overlaps() {
        let mut ed = Editor::new();
        let r = ed.crop.areas[0].rect;
        for _ in 1..24 {
            ed.crop.add_area(true);
            let a = &mut ed.crop.areas[ed.crop.active];
            a.rect = r;
            a.locked = true;
        }
        ed.frame(vec![]);
        let p = ed.photo().center();
        ed.trace(&[p, p + vec2(30., 16.), p + vec2(50., 22.)]);
        assert_eq!(ed.crop.active, 0);
        assert_ne!(ed.crop.areas[0].rect, r);
        assert!(ed.crop.areas[1..].iter().all(|a| a.locked && a.rect == r));
    }

    #[test]
    fn selection_menus_share_clipboard_actions_and_preserve_layout() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.frame(vec![]);
            let photo = ed.photo();
            let bar = ed.label("Highlight Selection").unwrap();
            ed.tap("Select Area");
            assert!(ed.label("Paste into Selection").is_none());
            assert!(ed.label("Copy Selection").unwrap().y < ed.label("Rectangle").unwrap().y);
            ed.tap("Select Area");
            ed.crop.menu.clipboard_image = true;
            for (name, action) in [
                ("Copy Selection", CropAction::CopySelection),
                ("Lift Selection", CropAction::LiftSelection),
                ("Paste into Selection", CropAction::Paste),
            ] {
                ed.tap("Select Area");
                ed.tap_transfer(name, action);
                ed.right_click(photo.center());
                assert!(egui::Popup::is_any_open(&ed.ctx));
                ed.tap_transfer(name, action);
                assert_eq!(ed.photo(), photo);
                assert_eq!(ed.label("Highlight Selection"), Some(bar));
                assert!(!ed.crop.can_step_area(false));
            }
        }
    }

    #[test]
    fn arrow_keys_nudge_in_photo_pixels_respect_locks_and_undo() {
        let mut ed = Editor::new();
        ed.frame(vec![]);
        ed.frame(vec![]);
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let p = ed.crop.areas[0].rect.center();
        ed.frame(vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)]);
        assert!((ed.crop.areas[0].rect.center().x - p.x - 1. / 400.).abs() < 1e-5);
        ed.input(egui::RawInput {
            modifiers: egui::Modifiers::SHIFT,
            events: vec![key(egui::Key::ArrowDown, egui::Modifiers::SHIFT)],
            ..Default::default()
        });
        assert!((ed.crop.areas[0].rect.center().y - p.y - 10. / 300.).abs() < 1e-5);
        ed.tap("Undo");
        assert!((ed.crop.areas[0].rect.center().y - p.y).abs() < 1e-5);
        ed.crop.toggle_lock(0);
        let before = ed.crop.areas[0].rect;
        ed.frame(vec![key(egui::Key::ArrowLeft, egui::Modifiers::NONE)]);
        assert_eq!(ed.crop.areas[0].rect, before);
    }

    #[test]
    fn modify_selection_drag_edge_undo_and_lock() {
        let mut ed = Editor::new();
        ed.frame(vec![]);
        let photo = ed.photo();
        let old = ed.crop.areas[0].rect;
        ed.right_click(photo.center());
        ed.tap("Modify Selection");
        assert!(ed.crop.modify.enabled);
        ed.frame(vec![]);
        ed.frame(vec![]);
        let edge = photo.min + old.right_center().to_vec2() * photo.size();
        ed.trace(&[edge, edge + vec2(15., 0.), edge + vec2(31., 0.)]);
        assert!(ed.crop.areas[0].rect.right() > old.right());
        assert!((ed.crop.areas[0].rect.left() - old.left()).abs() < 0.0001);
        ed.tap("Undo");
        assert_eq!(ed.crop.areas[0].rect, old);
        ed.right_click(photo.center());
        ed.tap("Modify Selection");
        ed.frame(vec![]);
        ed.trace(&[edge, edge + vec2(2., 0.)]);
        let dx = (ed.crop.areas[0].rect.right() - old.right()) * photo.width();
        assert!((dx - 2.).abs() < 0.1, "small drag moved {dx}");
        ed.crop.toggle_lock(0);
        ed.right_click(photo.center());
        assert!(ed.label("Modify Selection").is_none());
    }

    #[test]
    fn overlapping_areas_hover_select_locked_and_ignore_hidden_without_edits() {
        let mut ed = Editor::new();
        for _ in 1..64 {
            ed.crop.add_area(true);
        }
        for a in &mut ed.crop.areas {
            a.rect = Rect::from_min_max(pos2(0.2, 0.2), pos2(0.8, 0.8));
        }
        ed.crop.areas[63].visible = false;
        ed.crop.areas[62].name = "Cloud".into();
        ed.crop.areas[62].locked = true;
        ed.crop.areas[62].effect.shape = Shape::Ellipse;
        ed.crop.activate(0);
        ed.crop.toolbar.close_panel();
        let p = ed.photo().center();
        let revision = ed.crop.recovery_revision();
        ed.right_click(p);
        assert!(ed.label("Overlapping areas · 63").is_some());
        let name = "63  Cloud · Solid Fill";
        let row = ed.label(name).unwrap();
        ed.frame(vec![Event::PointerMoved(row)]);
        assert_eq!(ed.crop.menu.hovered, Some(62));
        assert_eq!(ed.crop.active, 0);
        ed.tap(name);
        ed.frame(vec![]);
        assert_eq!(ed.crop.active, 62);
        assert!(ed.crop.areas[62].locked);
        assert!(ed.crop.menu.hovered.is_none());
        assert_eq!(ed.crop.recovery_revision(), revision);
        assert!(!egui::Popup::is_any_open(&ed.ctx));
    }

    #[test]
    fn overlapping_areas_fit_short_windows_and_accept_touch_in_every_language() {
        use crate::{canvas::touch_events::touch, i18n::Language};
        for &language in Language::ALL {
            language.activate();
            for dark in [false, true] {
                let mut ed = Editor::new();
                ed.screen = vec2(720., 460.);
                theme::install_ui_font(&ed.ctx, false);
                ed.ctx.set_visuals(if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                });
                ed.ctx.data_mut(|d| d.insert_temp("touch-ui".into(), true));
                for _ in 1..8 {
                    ed.crop.add_area(true);
                }
                for area in &mut ed.crop.areas {
                    area.rect = Rect::from_min_max(pos2(0.1, 0.1), pos2(0.9, 0.9));
                }
                ed.crop.areas[7].name = "Sky".into();
                ed.crop.activate(0);
                ed.crop.toolbar.close_panel();
                ed.frame(vec![]);
                let p = ed.photo().center();
                ed.frame(vec![touch(1, TouchPhase::Start, p)]);
                ed.input(egui::RawInput {
                    time: Some(ed.ctx.input(|i| i.time) + 0.7),
                    ..Default::default()
                });
                ed.frame(vec![touch(1, TouchPhase::End, p)]);
                ed.frame(vec![]);
                let out = ed.frame(vec![]);
                let header = format!("{} · 8", tr("Overlapping areas"));
                let name = format!("8  Sky · {}", tr("Solid Fill"));
                for label in [&header, &name, tr("Modify Selection")] {
                    let (rect, clip) = out
                        .shapes
                        .iter()
                        .rev()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                Some((t.visual_bounding_rect(), shape.clip_rect))
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{language:?} missing {label}"));
                    assert!(
                        ed.ctx.content_rect().contains_rect(rect)
                            && clip.expand(2.).contains_rect(rect),
                        "{language:?} {label} {rect:?}, {clip:?}"
                    );
                }
                ed.tap(&name);
                assert_eq!(ed.crop.active, 7);
            }
        }
        Language::English.activate();
    }
    #[test]
    fn selection_menu_targets_rotated_shapes_holes_and_overlaps() {
        let mut ed = Editor::new();
        ed.crop.areas[0].effect.shape = Shape::Ellipse;
        ed.crop.areas[0].effect.rotation = 37.;
        ed.frame(vec![]);
        let photo = ed.photo();
        let to_screen = |p: Pos2| photo.min + p.to_vec2() * photo.size();
        let outside = ed.crop.areas[0].map_point([400, 300], pos2(0.32, 0.32), false);
        ed.right_click(to_screen(outside));
        assert!(!egui::Popup::is_any_open(&ed.ctx));
        ed.right_click(photo.center());
        assert!(ed.label("Paste into Selection").is_none());
        ed.tap("Invert Selection");
        assert!(!ed.crop.areas[0].contains([400, 300], pos2(0.5, 0.5)));
        ed.right_click(photo.center());
        assert!(!egui::Popup::is_any_open(&ed.ctx));
        ed.tap("Undo");
        ed.crop.add_area(true);
        ed.crop.activate(0);
        ed.frame(vec![]);
        ed.right_click(photo.center());
        assert_eq!(ed.crop.active, 0);
        ed.tap("Remove Area");
        assert_eq!(ed.crop.areas.len(), 1);
        let before = ed.crop.areas[0].effect.clone();
        assert!(before.can_make_transparent());
        assert!(ed.crop.areas[0].contains([400, 300], pos2(0.5, 0.5)));
        ed.right_click(photo.center());
        assert!(egui::Popup::is_any_open(&ed.ctx));
        ed.tap("Make Transparent");
        assert!(ed.crop.areas[0].effect.stacked());
        let image = RgbaImage::from_pixel(400, 300, Rgba([90, 40, 20, 255]));
        assert_eq!(ed.crop.apply_areas(image)[(200, 150)][3], 0);
        // The new adjustment's settings carry the same title as the menu entry.
        ed.tap("Close tool panel");
        ed.right_click(photo.center());
        assert!(egui::Popup::is_any_open(&ed.ctx));
        assert!(command_position(&ed.frame(vec![]), "Make Transparent").is_none());
        ed.frame(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(!egui::Popup::is_any_open(&ed.ctx));
        ed.tap("Undo");
        assert!(ed.crop.areas[0].effect.same_edit(&before));
    }

    #[test]
    fn selection_menu_targets_inactive_area_and_skips_hidden_copies() {
        let mut ed = Editor::new();
        ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.25, 0.5), vec2(0.24, 0.26));
        ed.crop.add_area(true);
        ed.crop.areas[1].rect = ed.crop.areas[0].rect.translate(vec2(0.5, 0.));
        ed.crop.toolbar.close_panel();
        let photo = ed.photo();
        let p = from_image(photo, ed.crop.areas[0].rect).center();
        ed.right_click(p);
        assert_eq!(ed.crop.active, 0);
        assert!(!ed.crop.can_step_area(false));
        // The strip has another Duplicate Area. Only click the one over the photo.
        let output = ed.frame(vec![]);
        let duplicate = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .iter()
            .find_map(|(_, n)| {
                let b = n.bounds()?;
                (n.label() == Some("Duplicate Area") && b.y1 < f64::from(photo.bottom()))
                    .then_some(pos2((b.x0 + b.x1) as f32 * 0.5, (b.y0 + b.y1) as f32 * 0.5))
            })
            .unwrap();
        for phase in [TouchPhase::Start, TouchPhase::End] {
            ed.frame(primary_touch(phase, duplicate));
        }
        assert_eq!(ed.crop.areas.len(), 3);
        assert_eq!(ed.crop.active, 2);
        assert!(ed.crop.areas[2].rect.center().x < 0.5);
        ed.tap("Undo");
        assert_eq!(ed.crop.areas.len(), 2);
        ed.tap("Redo");
        assert_eq!(ed.crop.areas.len(), 3);
        ed.crop.areas[2].visible = false;
        ed.crop.activate(1);
        ed.crop.toolbar.close_panel();
        ed.right_click(p);
        assert_eq!(ed.crop.active, 0);
        assert!(ed.label("Remove Area").is_some());
    }

    #[test]
    fn selection_menu_long_press_survives_release_but_drag_and_multitouch_cancel() {
        use crate::canvas::touch_events::touch;
        for native_only in [true, false] {
            let mut ed = Editor::new();
            ed.frame(vec![]);
            let p = ed.photo().center();
            let gesture = |phase| {
                if native_only {
                    vec![touch(1, phase, p)]
                } else {
                    primary_touch(phase, p)
                }
            };
            let wait = |ed: &mut Editor| {
                ed.input(egui::RawInput {
                    time: Some(ed.ctx.input(|i| i.time) + 0.7),
                    ..Default::default()
                });
            };
            ed.frame(gesture(TouchPhase::Start));
            ed.frame(vec![touch(2, TouchPhase::Start, p + vec2(20., 0.))]);
            wait(&mut ed);
            assert!(!egui::Popup::is_any_open(&ed.ctx));
            ed.frame(vec![touch(2, TouchPhase::End, p + vec2(20., 0.))]);
            ed.frame(gesture(TouchPhase::End));
            ed.frame(gesture(TouchPhase::Start));
            ed.frame(vec![touch(1, TouchPhase::Move, p + vec2(32., 0.))]);
            wait(&mut ed);
            assert!(!egui::Popup::is_any_open(&ed.ctx));
            ed.frame(gesture(TouchPhase::End));
            ed.frame(gesture(TouchPhase::Start));
            wait(&mut ed);
            assert!(egui::Popup::is_any_open(&ed.ctx));
            ed.frame(gesture(TouchPhase::End));
            assert!(ed.label("Remove Area").is_some());
            assert!(!ed.crop.can_step_area(false));
            ed.tap("Invert Selection");
            assert!(ed.crop.can_step_area(false));
            assert!(!ed.crop.areas[0].contains([400, 300], pos2(0.5, 0.5)));
        }
    }

    #[test]
    fn color_and_add_adjustment_keep_one_localized_target_caption() {
        for &language in crate::i18n::Language::ALL {
            language.activate();
            for full in [true, false] {
                let mut ed = Editor::new();
                theme::install_ui_font(&ed.ctx, false);
                ed.screen = vec2(680., 420.);
                let pixels = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
                ed.crop
                    .set_effect(RegionEffect::new(&ed.ctx, &pixels, 0., Mode::Color).unwrap());
                if full {
                    ed.crop.start_full(true);
                }
                let target = tr(if full { "Full Image" } else { "Selected Area" });
                for heading in ["Light & Color", "Add adjustment"] {
                    if heading == "Add adjustment" {
                        ed.tap(tr(heading));
                    }
                    ed.frame(vec![]);
                    let out = ed.frame(vec![]);
                    let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                        .unwrap()
                        .rect();
                    let mut captions = Vec::new();
                    for s in &out.shapes {
                        if let egui::Shape::Text(t) = &s.shape
                            && panel.contains(t.pos)
                            && [tr("Full Image"), tr("Selected Area")].contains(&t.galley.text())
                        {
                            assert!(!t.galley.elided, "{language:?} {heading} {target}");
                            captions.push(t.galley.text());
                        }
                    }
                    assert_eq!(captions, [target], "{language:?} {heading}");
                    assert_eq!(ed.crop.full_image(), full);
                }
            }
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn adjustment_panel_combines_edits_reuses_preview_and_supports_undo() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.frame(vec![]);
            let original = ed.crop.areas[0].effect.clone();
            ed.tap("Add adjustment");
            // The group starts collapsed, including the repeatable fill step.
            assert!(command_position(&ed.frame(vec![]), "Solid Fill").is_none());
            ed.choose_grouped("Creative", "Color Pop");
            ed.frame(vec![]);
            assert_eq!(ed.crop.areas.len(), 1);
            assert!(ed.crop.areas[0].effect.mode() == Mode::Pop);
            let texture = ed.crop.toolbar.composed_texture().unwrap();
            ed.frame(vec![]);
            assert_eq!(ed.crop.toolbar.composed_texture(), Some(texture));
            assert!(ed.label("Disable adjustment · Solid Fill").is_some());
            ed.tap("Undo");
            assert!(ed.crop.areas[0].effect.same_edit(&original));
            ed.tap("Redo");
            assert!(ed.crop.areas[0].effect.mode() == Mode::Pop);
            ed.tap("Select Area");
            assert!(ed.label("Copy Selection").is_some());
            assert!(ed.label("Lift Selection").is_some());
        }
    }

    #[test]
    fn clean_preview_keeps_live_adjustments_and_compare_shows_the_input_until_release() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.tap("Add adjustment");
            ed.choose_grouped("Color Effects", "Black & White");
            // The area strip also uses the composed texture for its thumbnail.
            // Check only the photo on the main canvas.
            let center = ed.photo().center();
            let drawn = |frame: &egui::FullOutput, texture| {
                frame.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Mesh(m)
                        if m.texture_id == texture && m.calc_bounds().contains(center))
                })
            };
            let live = ed.frame(vec![]);
            let result = ed.crop.toolbar.composed_texture().unwrap();
            assert!(drawn(&live, result));
            let before = ed.crop.areas[0].effect.clone();
            for (name, expect_result) in [("Clean preview", true), ("Hold to compare", false)] {
                let pos = ed.label(name).unwrap();
                ed.frame(primary_touch(TouchPhase::Start, pos));
                let held = ed.frame(vec![]);
                assert!(drawn(&held, egui::TextureId::Managed(12345)));
                assert_eq!(drawn(&held, result), expect_result, "{name}");
                assert!(command_position(&held, "Close tool panel").is_none());
                assert!(command_position(&held, "Close").is_none());
                ed.frame(primary_touch(TouchPhase::End, pos));
                assert!(drawn(&ed.frame(vec![]), result));
                assert!(ed.label("Close tool panel").is_some());
                assert!(ed.crop.areas[0].effect.same_edit(&before));
            }
            ed.tap("Undo");
            assert!(!ed.crop.areas[0].effect.stacked());
        }
    }

    #[test]
    fn adjustment_list_can_hide_reorder_remove_and_undo_a_step() {
        let mut ed = Editor::new();
        ed.tap("Add adjustment");
        ed.choose_grouped("Color Effects", "Black & White");
        let base = RgbaImage::from_pixel(400, 300, Rgba([201, 34, 102, 255]));
        let center = |ed: &Editor| ed.crop.apply_areas(base.clone())[(200, 150)];
        let grey = center(&ed);
        assert_eq!(grey[0], grey[1]);
        ed.tap("Disable adjustment · Solid Fill");
        assert_ne!(center(&ed), grey);
        ed.tap("Enable adjustment · Solid Fill");
        assert_eq!(center(&ed), grey);
        ed.tap("Move down · Solid Fill");
        let filled = center(&ed);
        assert_ne!(filled[0], filled[1]);
        ed.tap("Remove · Black & White");
        assert!(!ed.crop.areas[0].effect.stacked());
        ed.tap("Undo");
        assert!(ed.crop.areas[0].effect.stacked());
        assert_eq!(center(&ed), filled);
        ed.tap("Undo");
        assert_eq!(center(&ed), grey);
    }

    #[test]
    fn inserting_above_locked_adjustments_keeps_the_lock_on_the_original() {
        let mut ed = Editor::new();
        ed.tap("Add adjustment");
        ed.choose_grouped("Creative", "Color Pop");
        let center = ed.photo().center();
        ed.right_click(center);
        ed.tap("Lock Area");
        assert!(ed.crop.areas[0].locked);
        let original = ed.crop.areas[0].rect;
        ed.crop.paste(
            &ed.ctx,
            Ok(RgbaImage::from_pixel(16, 16, Rgba([10, 20, 30, 255]))),
        );
        assert_eq!(ed.crop.areas.len(), 2);
        assert!(ed.crop.areas[0].locked && !ed.crop.areas[1].locked);
        assert_eq!(ed.crop.areas[0].rect, original);
        ed.crop.step_area(&ed.ctx, false);
        assert_eq!(ed.crop.areas.len(), 1);
        assert!(ed.crop.areas[0].locked);
        ed.crop.step_area(&ed.ctx, true);
        assert!(ed.crop.areas[0].locked && !ed.crop.areas[1].locked);
    }

    #[test]
    fn switching_from_combined_adjustments_to_an_insert_or_healing_keeps_the_stack() {
        for tool in ["Add Text", "Healing Brush", "Paste Image"] {
            let mut ed = Editor::new();
            ed.tap("Add adjustment");
            ed.choose_grouped("Creative", "Color Pop");
            let original = ed.crop.areas[0].clone();
            assert!(original.effect.stacked());
            if tool == "Paste Image" {
                ed.crop.paste(&ed.ctx, Err("Cancelled".into()));
                assert_eq!(ed.crop.areas.len(), 1);
                ed.crop.paste(
                    &ed.ctx,
                    Ok(RgbaImage::from_pixel(16, 16, Rgba([15, 50, 23, 255]))),
                );
            } else {
                ed.tap(if tool == "Healing Brush" {
                    "Adjust"
                } else {
                    "Insert"
                });
                if tool == "Healing Brush" {
                    ed.choose_grouped("Retouch", tool);
                } else {
                    ed.tap(tool);
                }
            }
            assert_eq!(ed.crop.active, 1, "{tool}");
            assert_eq!(ed.crop.areas.len(), 2);
            assert!(ed.crop.areas[0].effect.same_edit(&original.effect));
            assert_eq!(ed.crop.areas[0].rect, original.rect);
            ed.crop.step_area(&ed.ctx, false);
            assert_eq!(ed.crop.areas.len(), 1);
            assert!(ed.crop.areas[0].effect.same_edit(&original.effect));
        }
    }

    #[test]
    fn clone_stamp_guides_mouse_preview_resampling_and_undo_in_both_themes() {
        let button = |pos, pressed, modifiers| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers,
        };
        let target = |out: &egui::FullOutput, p: Pos2, radius: f32| {
            out.shapes.iter().any(|s| {
                matches!(&s.shape,egui::Shape::Circle(c)
                if c.radius == radius && c.center.distance(p) < 3.)
            })
        };
        let drawn = |out: &egui::FullOutput, id| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Mesh(m) if m.texture_id == id))
        };
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.tap("Adjust");
            ed.choose_grouped("Retouch", "Clone Stamp");
            assert!(ed.label("Choose source").is_some());
            let photo = ed.photo();
            let bar = ed.label("Adjust");
            let source = photo.left_top() + vec2(62., 72.);
            let center = photo.center();
            let hover = ed.frame(vec![Event::PointerMoved(source)]);
            assert!(target(&hover, source, 10.));
            assert!(ed.crop.stamp_preview.is_none());
            for down in [true, false] {
                ed.frame(vec![button(source, down, egui::Modifiers::NONE)]);
            }
            assert!(ed.label("Paint").is_some());
            assert!(ed.label("Change source").is_some());
            let before = ed.crop.areas[0].effect.clone();
            let original = RgbaImage::from_fn(400, 300, |x, y| Rgba([x as u8, y as u8, 30, 255]));
            let copy = ed.crop.extract_selection(&original).unwrap();
            let hover = ed.frame(vec![Event::PointerMoved(center)]);
            assert!(target(&hover, source, 6.));
            let tile = hover
                .textures_delta
                .set
                .iter()
                .find_map(|(id, delta)| {
                    let [w, h] = delta.image.size();
                    (w > 4 && w < 30 && h > 4 && h < 30 && drawn(&hover, *id)).then_some(*id)
                })
                .expect("brush-sized texture");
            let still = ed.frame(vec![]);
            assert!(drawn(&still, tile));
            assert!(!still.textures_delta.set.iter().any(|(id, _)| *id == tile));
            assert!(!drawn(&ed.frame(vec![Event::PointerMoved(source)]), tile));
            let moved = ed.frame(vec![Event::PointerMoved(center + vec2(12., 0.))]);
            assert!(drawn(&moved, tile));
            assert!(ed.crop.areas[0].effect.same_edit(&before));
            assert_eq!(ed.crop.extract_selection(&original).unwrap(), copy);
            assert_eq!(ed.crop.apply_areas(original.clone()), original);
            ed.frame(vec![
                Event::PointerMoved(center),
                button(center, true, egui::Modifiers::NONE),
            ]);
            let delta = vec2(37., 14.);
            let paint = ed.frame(vec![Event::PointerMoved(center + delta)]);
            assert!(target(&paint, source + delta, 6.));
            assert!(!drawn(&paint, tile));
            ed.frame(vec![button(center + delta, false, egui::Modifiers::NONE)]);
            let released = ed.frame(vec![]);
            assert!(target(&released, source, 6.));
            assert!(!drawn(&released, tile));
            assert!(ed.crop.areas[0].effect.active());
            ed.tap("Undo");
            assert!(ed.crop.areas[0].effect.same_edit(&before));
            ed.frame(vec![Event::PointerMoved(center)]);
            assert!(ed.crop.can_step_area(true));
            ed.tap("Redo");
            let painted = ed.crop.apply_areas(original.clone());
            assert_ne!(painted, original);
            ed.tap("Change source");
            assert!(ed.label("Choose source").is_some());
            assert!(ed.crop.areas[0].effect.stamp_source().is_none());
            ed.trace(&[source]);
            let resample = center - vec2(42., 30.);
            for down in [true, false] {
                let out = ed.input(egui::RawInput {
                    modifiers: egui::Modifiers::ALT,
                    events: vec![
                        Event::PointerMoved(resample),
                        button(resample, down, egui::Modifiers::ALT),
                    ],
                    ..Default::default()
                });
                assert!(target(&out, resample, 10.));
            }
            assert_eq!(
                ed.crop.areas[0].effect.stamp_source(),
                Some(to_image(photo, resample))
            );
            assert_eq!(ed.crop.apply_areas(original), painted);
            assert_eq!(ed.photo(), photo);
            assert_eq!(ed.label("Adjust"), bar);
            ed.tap("Close tool panel");
            ed.frame(vec![Event::PointerMoved(center)]);
            assert!(ed.crop.stamp_preview.is_none());
        }
    }

    #[test]
    fn clone_stamp_steps_and_change_source_fit_compact_panels_in_every_language() {
        for &language in crate::i18n::Language::ALL {
            language.activate();
            let mut ed = Editor::new();
            ed.screen = vec2(680., 420.);
            ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.25, 0.65), vec2(0.22, 0.19));
            ed.crop.areas[0].effect.quick_tool(&ed.ctx, Mode::Stamp);
            let bar = ed.label(tr("Select Area")).unwrap();
            assert!(ed.label(tr("Choose source")).is_some());
            let photo = ed.photo();
            let source = from_image(photo, ed.crop.areas[0].rect).center();
            ed.trace(&[source]);
            assert!(
                ed.crop.areas[0].effect.stamp_source().is_some(),
                "source {}",
                language.id()
            );
            assert!(ed.label(tr("Paint")).is_some(), "{}", language.id());
            let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                .unwrap()
                .rect();
            let change = ed.label(tr("Change source")).unwrap();
            assert!(panel.contains(change), "{}", language.id());
            assert_eq!(ed.photo(), photo);
            assert_eq!(ed.label(tr("Select Area")), Some(bar));
            ed.tap(tr("Change source"));
            assert!(
                ed.crop.areas[0].effect.stamp_source().is_none(),
                "{}",
                language.id()
            );
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn clone_stamp_touch_sample_and_drag_are_separate_undo_steps() {
        let mut ed = Editor::new();
        ed.tap("Adjust");
        ed.choose_grouped("Retouch", "Clone Stamp");
        assert!(ed.crop.areas[0].effect.stamping());
        let photo = ed.photo();
        let center = photo.center();
        ed.trace(&[photo.left_top() + vec2(36., 36.)]);
        assert!(ed.crop.areas[0].effect.stamp_source().is_some());
        assert!(!ed.crop.areas[0].effect.active());
        ed.trace(&[center, center + vec2(25., 0.), center + vec2(42., 4.)]);
        assert!(ed.crop.areas[0].effect.active());
        ed.tap("Undo stroke");
        assert!(!ed.crop.areas[0].effect.active());
        assert!(ed.crop.areas[0].effect.stamp_source().is_some());
        ed.tap("Redo");
        assert!(ed.crop.areas[0].effect.active());
    }

    #[test]
    fn touch_wand_brush_and_color_have_an_undo_path() {
        let mut ed = Editor::new();
        let _ = ed.ctx.run(
            egui::RawInput {
                events: primary_touch(TouchPhase::End, pos2(10., 10.)),
                ..Default::default()
            },
            |ctx| crate::theme::input_style(ctx, true),
        );
        assert!(crate::theme::touch(&ed.ctx));
        ed.tap("Select Area");
        ed.tap("Magic Wand");
        assert!(ed.crop.drawing.is_some());
        let photo = ed.photo();
        let p = photo.left_center() + vec2(80., 0.);
        for phase in [TouchPhase::Start, TouchPhase::End] {
            ed.frame(primary_touch(phase, p));
        }
        ed.tap_footer("Done");
        assert!(ed.crop.drawing.is_none());
        assert_eq!(
            ed.crop.areas[0].rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.))
        );
        ed.tap("Select Area");
        ed.tap("Selection Brush");
        ed.tap("Subtract");
        let a = photo.left_center() + vec2(22., 0.);
        ed.trace(&[a, a + vec2(44., 0.), a + vec2(60., 6.)]);
        ed.frame(vec![]);
        let first = ed.crop.areas[0].effect.shape.clone();
        let b = a + vec2(0., 75.);
        ed.trace(&[b, b + vec2(50., 0.)]);
        assert!(ed.crop.areas[0].effect.shape != first);
        ed.tap_footer("Undo");
        assert!(ed.crop.areas[0].effect.shape == first);
        ed.tap_footer("Redo");
        ed.tap_footer("Done");
        assert!(ed.crop.drawing.is_none());
        let after = ed.crop.areas[0].effect.shape.clone();
        assert!(!after.contains(ed.crop.areas[0].rect, to_image(photo, a + vec2(32., 0.))));
        ed.tap_footer("Undo");
        assert!(ed.crop.areas[0].effect.shape != after);
        ed.tap_footer("Redo");
        assert!(ed.crop.areas[0].effect.shape == after);
        ed.tap("Adjust");
        ed.tap("Light & Color");
        assert!(ed.crop.areas[0].effect.mode() == Mode::Color);
        // The full palette keeps colour and detail on their own tabs.
        ed.screen = vec2(1360., 1120.);
        for (tab, labels) in [
            (
                "Light",
                &[
                    "Exposure",
                    "Brightness",
                    "Contrast",
                    "Highlights",
                    "Shadows",
                    "Whites",
                    "Blacks",
                ][..],
            ),
            ("Color", &["Warmth", "Saturation", "Vibrance", "Tint"][..]),
            (
                "Detail",
                &["Clarity", "Sharpness", "Film grain", "Opacity"][..],
            ),
        ] {
            ed.tap(tab);
            for label in labels {
                assert!(ed.label(label).is_some(), "{label}");
            }
        }
    }

    #[test]
    fn healing_keeps_the_selected_outline_when_painting_and_revisiting_the_panel() {
        for dark in [false, true] {
            let mut ed = Editor::new();
            ed.ctx.set_visuals(if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            let src = RgbaImage::from_pixel(400, 300, Rgba([75, 92, 120, 255]));
            ed.crop
                .set_effect(RegionEffect::new(&ed.ctx, &src, 0., Mode::Select).unwrap());
            let selection = Rect::from_min_max(pos2(0.35, 0.32), pos2(0.65, 0.68));
            ed.crop.areas[0].rect = selection;
            ed.crop.areas[0].effect.shape = Shape::Ellipse;
            ed.tap("Adjust");
            ed.choose_grouped("Retouch", "Healing Brush");
            let outline = |ed: &mut Editor| {
                let expected = from_image(ed.photo(), selection);
                ed.frame(vec![Event::PointerGone]);
                let out = ed.frame(vec![]);
                assert!(out.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Ellipse(e) if e.center.distance(expected.center()) < 1.
                        && (e.radius - expected.size() * 0.5).length() < 1.
                        && e.stroke.color == Color32::WHITE)));
                expected
            };
            let frame = outline(&mut ed);
            let corner = frame.min + vec2(5., 5.);
            ed.trace(&[corner]);
            ed.trace(&[corner, frame.center()]);
            assert!(!ed.crop.has_adjustments());
            ed.trace(&[frame.center(), frame.right_center() + vec2(20., 0.)]);
            assert!(ed.crop.areas[0].effect.active());
            outline(&mut ed);
            assert!(ed.crop.toolbar.composed_texture().is_some());
            ed.tap("Undo");
            assert!(!ed.crop.has_adjustments());
            outline(&mut ed);
            ed.tap("Redo");
            ed.crop.add_area(false);
            ed.crop.areas[1].effect.quick_tool(&ed.ctx, Mode::Mono);
            ed.tap("1. Healing Brush");
            assert_eq!(ed.crop.active, 0);
            assert!(ed.crop.toolbar.settings_open());
            outline(&mut ed);
        }
    }

    #[test]
    fn healing_move_exit_and_panel_reselection_never_paint_during_a_drag() {
        for exit in [
            "Move Area",
            "Close tool panel",
            "Escape",
            "1. Healing Brush",
        ] {
            let mut ed = Editor::new();
            ed.tap("Adjust");
            ed.choose_grouped("Retouch", "Healing Brush");
            let center = |ed: &mut Editor| from_image(ed.photo(), ed.crop.areas[0].rect).center();
            let p = center(&mut ed);
            ed.trace(&[p]);
            let healed = ed.crop.areas[0].clone();
            assert!(healed.effect.active());
            if exit == "Escape" {
                ed.frame(vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            } else {
                ed.tap(exit);
            }
            let p = center(&mut ed);
            let delta = vec2(72., 36.);
            ed.trace(&[p, p + delta * 0.5, p + delta]);
            let moved = ed.crop.areas[0].rect;
            assert_ne!(moved, healed.rect, "{exit}");
            assert!(ed.crop.areas[0].effect.same_edit(&healed.effect), "{exit}");
            ed.crop.step_area(&ed.ctx, false);
            assert_eq!(ed.crop.areas[0].rect, healed.rect, "{exit}");
            ed.crop.step_area(&ed.ctx, true);
            assert_eq!(ed.crop.areas[0].rect, moved, "{exit}");
            ed.tap("1. Healing Brush");
            ed.tap("Paint");
            let p = center(&mut ed);
            ed.trace(&[p, p + vec2(24., 12.)]);
            assert_eq!(ed.crop.areas[0].rect, moved, "{exit}");
            assert!(!ed.crop.areas[0].effect.same_edit(&healed.effect), "{exit}");
            ed.tap("Undo stroke");
            assert!(ed.crop.areas[0].effect.same_edit(&healed.effect), "{exit}");
        }
    }

    #[test]
    fn healing_panel_follows_its_button_instead_of_avoiding_the_whole_photo() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            for screen in [vec2(810., 720.), vec2(680., 420.), vec2(1200., 800.)] {
                let mut ed = Editor::new();
                ed.screen = screen;
                theme::set_appearance(&ed.ctx, theme);
                theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
                ed.crop.set_effect(
                    RegionEffect::new(&ed.ctx, &RgbaImage::new(400, 300), 0., Mode::Heal).unwrap(),
                );
                let rect = |ed: &Editor, name: &'static str| {
                    egui::AreaState::load(&ed.ctx, name.into()).unwrap().rect()
                };
                let adjust = ed.label("Adjust").unwrap();
                let photo = ed.photo();
                for (tool, up) in [("Adjust", false), ("Insert", false), ("Adjust", true)] {
                    if up {
                        let bar = rect(&ed, "area-context-tools");
                        let grip = bar.min + vec2(12., 20.);
                        let delta = vec2(0., screen.y - grip.y);
                        ed.trace(&[grip, grip + delta * 0.5, grip + delta]);
                    }
                    let button = ed.label(tool).unwrap();
                    ed.tap(tool);
                    ed.frame(vec![]);
                    ed.frame(vec![]);
                    let bar = rect(&ed, "area-context-tools");
                    let panel = rect(&ed, "area-tool-panel");
                    let gap = if up {
                        bar.top() - panel.bottom()
                    } else {
                        panel.top() - bar.bottom()
                    };
                    assert!(
                        (5.0..=7.0).contains(&gap)
                            && (panel.left()..=panel.right()).contains(&button.x)
                            && Rect::from_min_size(Pos2::ZERO, screen).contains_rect(panel),
                        "{tool} up={up} {screen:?} {button:?} {bar:?} {panel:?}"
                    );
                    assert_eq!(ed.photo(), photo);
                    if !up {
                        assert!(bar.contains(adjust));
                    }
                }
            }
        }
    }

    #[test]
    fn adjust_and_its_controls_stay_clear_of_the_active_selection() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            for (screen, center, extent, angle) in [
                (vec2(1000., 760.), pos2(0.5, 0.5), vec2(0.4, 0.4), 0.),
                (vec2(920., 720.), pos2(0.5, 0.5), vec2(0.92, 0.36), 0.),
                (vec2(960., 720.), pos2(0.5, 0.78), vec2(0.89, 0.25), 0.),
                (vec2(960., 720.), pos2(0.5, 0.16), vec2(0.89, 0.25), 0.),
                (vec2(1200., 800.), pos2(0.25, 0.5), vec2(0.23, 0.98), 0.),
                (vec2(1100., 760.), pos2(0.76, 0.48), vec2(0.32, 0.37), 35.),
                (vec2(680., 420.), pos2(0.19, 0.55), vec2(0.24, 0.33), 0.),
            ] {
                let mut ed = Editor::new();
                ed.screen = screen;
                theme::set_appearance(&ed.ctx, theme);
                theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
                ed.crop.areas[0].rect = Rect::from_center_size(center, extent);
                ed.crop.areas[0].effect.rotation = angle;
                ed.frame(vec![]);
                let photo = ed.photo();
                let frame = from_image(photo, ed.crop.areas[0].world_bounds([400, 300]));
                let knob = ed.crop.areas[0].knob(photo, [400, 300]).1;
                for tool in ["Adjust", "Blur", "Add adjustment", "Pixelate"] {
                    ed.tap(tool);
                    ed.frame(vec![]);
                    assert_eq!(ed.photo(), photo);
                    let rect = |name: &'static str| {
                        egui::AreaState::load(&ed.ctx, name.into()).unwrap().rect()
                    };
                    let bar = rect("area-context-tools");
                    let panel = rect("area-tool-panel");
                    assert!(
                        !bar.intersects(frame)
                            && !panel.intersects(frame)
                            && !bar.intersects(panel)
                            && !panel.intersects(Rect::from_center_size(knob, Vec2::splat(26.)))
                            && ed.canvas_bounds().contains_rect(panel),
                        "{tool} {screen:?} {frame:?} {knob:?} {bar:?} {panel:?}"
                    );
                }
                assert!(ed.crop.areas[0].effect.stacked());
                assert!(ed.crop.areas[0].effect.mode() == Mode::Pixelate);
            }
        }
    }

    #[test]
    fn large_selection_allows_moving_adjust_independently_and_resetting_it() {
        let mut ed = Editor::new();
        ed.crop.areas[0].rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        ed.tap("Adjust");
        let photo = ed.photo();
        let panel = |ed: &Editor| {
            egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                .unwrap()
                .rect()
        };
        let bar = ed.label("Highlight Selection").unwrap();
        let original = panel(&ed);
        let knob = ed.crop.areas[0].knob(photo, [400, 300]).1;
        assert!(!original.contains(knob) && !original.contains(photo.center()));
        let grip = original.min + vec2(17., 23.);
        let delta = vec2(370. * (photo.center().x - original.center().x).signum(), 0.);
        ed.trace(&[grip, grip + delta * 0.5, grip + delta]);
        assert_eq!(ed.label("Highlight Selection"), Some(bar));
        assert_eq!(ed.photo(), photo);
        let moved = panel(&ed);
        assert!(
            moved.min.distance(original.min + delta) < 1.,
            "{original:?} {moved:?}"
        );
        assert!(!ed.crop.can_step_area(false));
        let title = moved.min + vec2(77., 23.);
        for _ in 0..2 {
            ed.trace(&[title]);
        }
        ed.frame(vec![]);
        assert_eq!(panel(&ed), original);
        assert!(!ed.crop.can_step_area(false));
        ed.tap("Blur");
        assert!(ed.crop.areas[0].effect.mode() == Mode::Blur);
        ed.frame(vec![]);
        let settings = panel(&ed);
        // When opening upwards the shorter slider panel stays aligned
        // to the same bottom edge as the taller menu.
        assert_eq!(settings.left(), original.left());
        assert!(settings.bottom() == original.bottom() || settings.top() == original.top());
        let header = settings.min + vec2(77., 23.);
        ed.trace(&[header, header + delta]);
        ed.frame(vec![]);
        assert!(panel(&ed).min.distance(settings.min + delta) < 1.);
        ed.tap("Close tool panel");
        ed.tap("Adjust");
        ed.frame(vec![]);
        assert_eq!(panel(&ed), original);
    }

    #[test]
    fn edit_area_floating_panels_keep_the_photo_and_actions_in_place() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            for screen in [vec2(680., 420.), vec2(1100., 760.)] {
                let mut ed = Editor::new();
                ed.screen = screen;
                theme::set_appearance(&ed.ctx, theme);
                theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
                ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.25, 0.65), vec2(0.22, 0.19));
                let apply = ed.label("Apply").unwrap();
                let photo = ed.photo();
                ed.crop.menu.clipboard_image = true;
                let bounds = ed.canvas_bounds();
                assert!(photo.center().distance(bounds.center()) < 1.);
                assert!(
                    photo.top().min(photo.left()) < 15.,
                    "unused canvas: {photo:?}"
                );
                for (menu, labels) in [
                    (
                        "Insert",
                        &[
                            "Insert from file…",
                            "Paste Image",
                            "Add Text",
                            "Emoji",
                            "Watermark",
                            "My Stickers",
                            "SVG",
                            "Draw",
                        ][..],
                    ),
                    (
                        "Select Area",
                        &[
                            "Copy Selection",
                            "Lift Selection",
                            "Paste into Selection",
                            "Rectangle",
                            "Ellipse",
                            "Polygon",
                            "Draw",
                            "Magic Wand",
                            "Selection Brush",
                        ][..],
                    ),
                    (
                        "Adjust",
                        &[
                            "Blur",
                            "Pixelate",
                            "Light & Color",
                            "Sharpen",
                            "Light & Color ▾",
                            "Color Effects ▾",
                            "Retouch ▾",
                            "Creative ▾",
                            "Detail ▾",
                            "Blur & Privacy ▾",
                        ][..],
                    ),
                ] {
                    ed.tap(menu);
                    ed.frame(vec![]);
                    let out = ed.frame(vec![]);
                    let bar = egui::AreaState::load(&ed.ctx, "area-context-tools".into())
                        .unwrap()
                        .rect();
                    let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                        .unwrap()
                        .rect();
                    assert!(
                        bounds.contains_rect(bar)
                            && bounds.contains_rect(panel)
                            && !bar.intersects(panel),
                        "{bounds:?} {bar:?} {panel:?}"
                    );
                    assert!(!panel.contains(ed.crop.areas[0].knob(photo, [400, 300]).1));
                    if screen.x > 1000. {
                        assert!(!panel.intersects(from_image(photo, ed.crop.areas[0].rect)));
                    }
                    let visible = |out: &egui::FullOutput, label: &str| {
                        out.platform_output
                            .accesskit_update
                            .as_ref()
                            .unwrap()
                            .nodes
                            .iter()
                            .any(|(_, n)| {
                                n.label() == Some(label)
                                    && n.bounds().is_some_and(|b| {
                                        panel.expand(1.).contains_rect(Rect::from_min_max(
                                            pos2(b.x0 as f32, b.y0 as f32),
                                            pos2(b.x1 as f32, b.y1 as f32),
                                        ))
                                    })
                            })
                    };
                    // Compact panels scroll so translated tool names remain readable.
                    // The first row must be visible, and every action reachable.
                    assert!(visible(&out, labels[0]), "{menu} {panel:?}");
                    let mut remaining: Vec<_> = labels
                        .iter()
                        .copied()
                        .filter(|name| !visible(&out, name))
                        .collect();
                    if menu != "Select Area" {
                        for _ in 0..18 {
                            if remaining.is_empty() {
                                break;
                            }
                            let scrolled = ed.scroll_panel(panel, -30.);
                            remaining.retain(|name| !visible(&scrolled, name));
                        }
                    }
                    assert!(remaining.is_empty(), "missing {remaining:?} in {panel:?}");
                    assert_eq!(ed.photo(), photo);
                    assert_eq!(ed.label("Apply"), Some(apply));
                    assert!(!ed.crop.can_step_area(false));
                }
                ed.tap_panel_item("Sharpen");
                assert!(
                    ed.crop.areas[0].effect.mode() == Mode::Sharpen,
                    "{screen:?}"
                );
                ed.tap("Close tool panel");
                assert!(ed.label("Strength").is_none());
                ed.tap("Adjust");
                if screen.x < 700. {
                    let panel = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
                        .unwrap()
                        .rect();
                    for _ in 0..8 {
                        ed.scroll_panel(panel, 30.);
                    }
                }
                ed.choose_grouped("Light & Color", "Shadows & Highlights");
                assert!(ed.label("Shadows").is_some() && ed.label("Highlights").is_some());
                assert_eq!(ed.photo(), photo);
                ed.tap("Insert");
                ed.tap("Draw");
                ed.frame(vec![]);
                assert_eq!(ed.photo(), photo);
                ed.tap("Cancel");
                assert!(ed.crop.ink.is_none());
                assert_eq!(ed.photo(), photo);
            }
        }
    }

    #[test]
    fn edit_area_popup_and_escape_leave_the_edit_intact() {
        let mut ed = Editor::new();
        ed.tap("Insert");
        ed.tap("Emoji");
        ed.frame(vec![]);
        assert!(egui::Popup::is_any_open(&ed.ctx));
        let escape = || Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        ed.frame(vec![escape()]);
        assert!(!egui::Popup::is_any_open(&ed.ctx));
        assert!(ed.label("Opacity").is_some());
        ed.frame(vec![escape()]);
        assert!(ed.label("Opacity").is_none());
        assert!(ed.crop.areas[0].effect.has_insert());
        ed.crop.step_area(&ed.ctx, false);
        assert!(ed.crop.areas[0].effect.mode() == Mode::Fill);
        assert!(!ed.crop.can_step_area(false));
    }

    #[test]
    fn edit_area_selection_toolbar_touch_and_hover_are_preview_only() {
        for theme in [egui::ThemePreference::Light, egui::ThemePreference::Dark] {
            let mut ed = Editor::new();
            theme::set_appearance(&ed.ctx, theme);
            theme::apply(&ed.ctx, crate::layout::Layout::StudioDesk);
            ed.frame(vec![]);
            let photo = ed.photo();
            let toolbar = egui::AreaState::load(&ed.ctx, "area-context-tools".into())
                .unwrap()
                .rect();
            assert!(
                !toolbar.intersects(from_image(photo, ed.crop.areas[0].rect)),
                "{toolbar:?} {photo:?}"
            );
            let photo_blank = RgbaImage::new(400, 300);
            let before = ed.crop.apply_areas(photo_blank.clone());
            let original = ed.frame(vec![]);
            for name in ["Blur", "Pixelate", "Shadows & Highlights", "Solid Fill"] {
                assert!(command_position(&original, name).is_none(), "{name}");
            }
            let effect_texture = |out: &egui::FullOutput| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Mesh(m)
                            if m.texture_id != egui::TextureId::Managed(12345)
                                && m.texture_id != egui::TextureId::default()
                                && m.calc_bounds().contains(photo.center()) =>
                        {
                            Some(m.texture_id)
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let original_texture = effect_texture(&original);
            ed.tap("Adjust");
            let on_blur = ed.label("Blur").unwrap();
            assert_eq!(
                effect_texture(&ed.frame(vec![Event::PointerMoved(on_blur)])),
                original_texture
            );
            let out = ed.input(egui::RawInput {
                time: Some(ed.ctx.input(|i| i.time) + 0.4),
                ..Default::default()
            });
            assert!(ed.crop.areas[0].effect.mode() == Mode::Fill);
            assert_eq!(ed.crop.apply_areas(photo_blank.clone()), before);
            assert!(!ed.crop.can_step_area(false));
            assert_ne!(effect_texture(&out), original_texture);
            let restored = ed.frame(vec![Event::PointerMoved(toolbar.center())]);
            assert_eq!(effect_texture(&restored), original_texture);
            assert!(!ed.crop.can_step_area(false));
            ed.tap("Highlight Selection");
            let tinted = ed.frame(vec![]);
            assert!(tinted.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                if m.vertices.iter().all(|v| v.color.a() < 100) && m.calc_bounds().contains(photo.center()))));
            assert_eq!(ed.crop.apply_areas(photo_blank.clone()), before);
            assert!(!ed.crop.can_step_area(false));
            ed.tap("Subtract");
            assert_eq!(
                ed.crop.drawing.as_ref().unwrap().mode,
                SelectionMode::Subtract
            );
            ed.frame(vec![]);
            assert_eq!(ed.photo(), photo);
            ed.tap("Ellipse");
            let p = photo.center();
            ed.frame(primary_touch(TouchPhase::Start, p - vec2(60., 44.)));
            ed.frame(primary_touch(TouchPhase::Move, p + vec2(60., 44.)));
            assert!(!ed.crop.areas[0].contains([400, 300], pos2(0.5, 0.5)));
            ed.frame(primary_touch(TouchPhase::End, p + vec2(60., 44.)));
            assert!(ed.crop.drawing.is_none());
            assert_eq!(ed.crop.apply_areas(photo_blank.clone())[(200, 150)][3], 0);
            ed.crop.step_area(&ed.ctx, false);
            assert_eq!(ed.crop.apply_areas(photo_blank), before);
            assert!(!ed.crop.can_step_area(false));
            ed.frame(vec![]);
            let grip = toolbar.left_center() + vec2(12., 0.);
            ed.trace(&[grip, grip + vec2(40., 10.), grip + vec2(70., 10.)]);
            ed.frame(vec![]);
            let moved = egui::AreaState::load(&ed.ctx, "area-context-tools".into())
                .unwrap()
                .rect();
            assert!((moved.left() - toolbar.left()).abs() > 30.);
            assert!(!ed.crop.can_step_area(false));
            ed.tap("Adjust");
            ed.tap("Blur");
            assert!(ed.crop.areas[0].effect.mode() == Mode::Blur);
            assert!(!ed.crop.can_step_area(true));
        }
    }

    #[test]
    fn edit_area_adjust_undo_redo_keeps_slider_drags_separate_from_tool_changes() {
        let mut ed = Editor::new();
        ed.tap("Adjust");
        ed.choose_grouped("Light & Color", "Shadows & Highlights");
        let neutral = ed.crop.areas[0].effect.history_copy();
        assert!(neutral.mode() == Mode::Light && !neutral.active());
        let y = ed.label("Shadows").unwrap().y;
        let x = egui::AreaState::load(&ed.ctx, "area-tool-panel".into())
            .unwrap()
            .rect()
            .center()
            .x;
        ed.trace(&[pos2(x, y), pos2(x + 25., y), pos2(x + 55., y)]);
        let adjusted = ed.crop.areas[0].effect.history_copy();
        assert!(adjusted.active());

        ed.tap("Undo");
        assert!(ed.crop.areas[0].effect.same_edit(&neutral));
        ed.tap("Undo");
        assert!(ed.crop.areas[0].effect.mode() == Mode::Fill);
        assert!(!ed.crop.can_step_area(false));

        // Looking at another tool must leave the redo branch intact.
        ed.tap("Adjust");
        let pos = ed.label("Pixelate").unwrap();
        ed.frame(vec![Event::PointerMoved(pos)]);
        ed.input(egui::RawInput {
            time: Some(ed.ctx.input(|i| i.time) + 0.4),
            ..Default::default()
        });
        ed.tap("Redo");
        assert!(ed.crop.areas[0].effect.same_edit(&neutral));
        ed.tap("Redo");
        assert!(ed.crop.areas[0].effect.same_edit(&adjusted));
        assert!(!ed.crop.can_step_area(true));
    }

    #[test]
    fn edit_area_selection_menu_all_languages_can_change_tool_and_cancel() {
        for &language in crate::i18n::Language::ALL {
            language.activate();
            let mut ed = Editor::new();
            ed.tap(tr("Select Area"));
            ed.tap(tr("Subtract"));
            assert_eq!(
                ed.crop.drawing.as_ref().unwrap().mode,
                SelectionMode::Subtract
            );
            ed.tap(tr("Intersect"));
            ed.tap(tr("Polygon"));
            assert_eq!(
                ed.crop.drawing.as_ref().unwrap().mode,
                SelectionMode::Intersect
            );
            assert!(ed.crop.drawing.as_ref().unwrap().tool == Tool::Polygon);
            ed.tap_footer(tr("Cancel"));
            assert!(ed.crop.drawing.is_none());
            assert!(!ed.crop.can_step_area(false));
        }
        crate::i18n::Language::English.activate();
    }

    #[test]
    fn edit_area_polygon_keeps_rapid_distinct_points_with_many_overlapping_areas() {
        for touch in [false, true] {
            let mut ed = Editor::new();
            for i in 1..48 {
                ed.crop.add_area(true);
                ed.crop.areas[i].rect =
                    CropSelection::default_area().translate(vec2(i as f32 * 0.001, 0.));
            }
            let active = 15;
            ed.crop.activate(active);
            let before = ed.crop.areas.clone();
            ed.tap("Select Area");
            ed.tap("Polygon");
            ed.frame(vec![]);
            let point = |ed: &mut Editor, pos| {
                if touch {
                    ed.trace(&[pos]);
                } else {
                    ed.frame(vec![Event::PointerMoved(pos)]);
                    for pressed in [true, false] {
                        ed.frame(vec![Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        }]);
                    }
                }
            };
            let start = pos2(370., 260.);
            point(&mut ed, start);
            // Pause to choose the next corner, then place two different points quickly.
            ed.input(egui::RawInput {
                time: Some(ed.ctx.input(|i| i.time) + 1.),
                ..Default::default()
            });
            point(&mut ed, pos2(595., 252.));
            point(&mut ed, pos2(644., 439.));
            assert!(
                ed.crop.drawing.is_some(),
                "third point closed an unfinished polygon (touch={touch})"
            );
            point(&mut ed, pos2(402., 461.));
            assert_eq!(ed.crop.drawing.as_ref().unwrap().points.len(), 4);
            ed.tap("Undo point");
            assert_eq!(ed.crop.drawing.as_ref().unwrap().points.len(), 3);
            ed.crop.step_area(&ed.ctx, true);
            assert_eq!(ed.crop.drawing.as_ref().unwrap().points.len(), 4);
            if touch {
                point(&mut ed, start);
            } else {
                // Finish by double-clicking the final point, with a little jitter.
                point(&mut ed, pos2(402., 461.));
                point(&mut ed, pos2(405., 461.));
            }
            assert!(ed.crop.drawing.is_none());
            assert_eq!(ed.crop.active, active);
            assert_eq!(ed.crop.areas[active].vertices([400, 300]).len(), 4);
            ed.crop.step_area(&ed.ctx, false);
            assert!(!ed.crop.can_step_area(false));
            assert!(matches!(
                ed.crop.areas[active].effect.shape,
                Shape::Rectangle
            ));
            ed.crop.step_area(&ed.ctx, true);
            assert_eq!(ed.crop.areas[active].vertices([400, 300]).len(), 4);
            let image = ed
                .frame(vec![])
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                        Some(m.calc_bounds())
                    }
                    _ => None,
                })
                .unwrap();
            let vertices = ed.crop.areas[active].vertices([400, 300]);
            let corner = image.min + vertices[0].to_vec2() * image.size();
            ed.trace(&[
                corner,
                corner + vec2(10., 8.),
                corner + vec2(21., 16.),
                corner + vec2(32., 17.),
            ]);
            let moved = ed.crop.areas[active].vertices([400, 300]);
            assert!(
                moved[0].distance(vertices[0]) > 0.02,
                "touch={touch} active={} image={image:?} corner={corner:?} vertices={vertices:?} moved={moved:?}",
                ed.crop.active
            );
            assert_eq!(ed.crop.active, active);
            ed.crop.step_area(&ed.ctx, false);
            assert_eq!(ed.crop.areas[active].vertices([400, 300]), vertices);
            ed.crop.step_area(&ed.ctx, true);
            assert_eq!(ed.crop.areas[active].vertices([400, 300]), moved);
            assert_eq!(ed.crop.areas.len(), before.len());
            for (i, (a, b)) in ed.crop.areas.iter().zip(&before).enumerate() {
                if i != active {
                    assert_eq!(a.rect, b.rect);
                    assert!(a.effect.same_edit(&b.effect));
                }
            }
        }
    }

    #[test]
    fn edit_area_touch_trace_and_ink_are_separate_and_can_undo_strokes() {
        let mut ed = Editor::new();
        ed.tap("Select Area");
        ed.tap("Draw");
        assert!(ed.crop.drawing.is_some());
        ed.trace(&[
            pos2(381., 282.),
            pos2(618., 300.),
            pos2(605., 479.),
            pos2(390., 465.),
        ]);
        assert!(ed.crop.drawing.is_none());
        assert!(matches!(ed.crop.areas[0].effect.shape, Shape::Freehand(_)));
        ed.tap("Insert");
        ed.tap("Draw");
        assert!(ed.crop.ink.is_some());
        ed.trace(&[pos2(387., 311.), pos2(581., 413.), pos2(612., 338.)]);
        assert!(ed.crop.ink.as_ref().unwrap().pending());
        ed.tap("Undo stroke");
        assert!(!ed.crop.ink.as_ref().unwrap().pending());
        ed.crop.step_area(&ed.ctx, true);
        assert!(ed.crop.ink.as_ref().unwrap().pending());
        ed.crop.step_area(&ed.ctx, false);
        ed.trace(&[pos2(392., 310.), pos2(530., 418.), pos2(617., 326.)]);
        ed.tap("Done");
        assert!(ed.crop.ink.is_none());
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.areas[1].effect.description().1, "Draw");
        ed.crop.step_area(&ed.ctx, false);
        assert!(ed.crop.ink.is_none() && ed.crop.areas.len() == 1);
        ed.crop.step_area(&ed.ctx, true);
        assert_eq!(ed.crop.areas.len(), 2);
        ed.crop.areas[0].visible = false;
        let out = ed.crop.apply_areas(RgbaImage::new(400, 300));
        assert!(out.pixels().any(|p| p[0] == 237 && p[3] > 240));
        assert_eq!(out[(0, 0)][3], 0);
    }

    #[test]
    fn mouse_can_trace_a_selection_and_insert_a_drawing_without_touch() {
        let mut ed = Editor::new();
        fn drag(ed: &mut Editor, points: &[Pos2]) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            ed.frame(vec![
                Event::PointerMoved(points[0]),
                button(points[0], true),
            ]);
            for &p in &points[1..] {
                ed.frame(vec![Event::PointerMoved(p)]);
            }
            ed.frame(vec![button(*points.last().unwrap(), false)]);
        }
        fn click(ed: &mut Editor, name: &str) {
            let pos = ed.label(name).unwrap_or_else(|| panic!("Missing {name}"));
            drag(ed, &[pos]);
        }
        click(&mut ed, "Select Area");
        click(&mut ed, "Draw");
        drag(
            &mut ed,
            &[
                pos2(380., 290.),
                pos2(610., 300.),
                pos2(550., 460.),
                pos2(390., 465.),
            ],
        );
        assert!(matches!(ed.crop.areas[0].effect.shape, Shape::Freehand(_)));
        assert!(ed.crop.drawing.is_none());
        click(&mut ed, "Insert");
        click(&mut ed, "Draw");
        drag(
            &mut ed,
            &[pos2(390., 390.), pos2(500., 430.), pos2(620., 300.)],
        );
        click(&mut ed, "Done");
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.areas[ed.crop.active].effect.description().1, "Draw");
        assert!(!ed.ctx.input(|i| i.has_touch_screen()));
    }

    #[test]
    fn only_the_active_outline_persists_after_lift_and_focus_loss() {
        let mut ed = Editor::new();
        ed.crop.add_area(true);
        ed.crop.toolbar.close_panel(); // Keep both target centres available for hit testing.
        for (idx, area) in ed.crop.areas.iter_mut().enumerate() {
            area.rect = Rect::from_center_size(pos2(0.25 + idx as f32 * 0.5, 0.5), vec2(0.3, 0.25));
            area.effect.shape = Shape::Ellipse;
        }
        ed.frame(vec![]);
        let first = ed.frame(vec![]);
        let image = first
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .unwrap();
        let counts = |out: &egui::FullOutput| {
            let mut ellipses = 0;
            for s in &out.shapes {
                match &s.shape {
                    // The floating toolbar's ellipse icon can also lie over the photo.
                    egui::Shape::Ellipse(e)
                        if image.contains(e.center) && e.radius.x > image.width() * 0.1 =>
                    {
                        ellipses += 1
                    }
                    egui::Shape::Path(path)
                        if path.closed
                            && path.points.len() == 4
                            && image.contains(path.points[0]) =>
                    {
                        panic!("extra selection rectangle")
                    }
                    _ => {}
                }
            }
            ellipses
        };
        // Two contrast strokes on one ellipse. The inactive area has no guide.
        assert_eq!(counts(&first), 2);
        let over = ed.frame(vec![Event::PointerMoved(
            image.center() + vec2(0.25 * image.width(), 0.),
        )]);
        assert_eq!(counts(&over), 2);
        let away = ed.frame(vec![Event::PointerMoved(
            image.center() - vec2(0.25 * image.width(), 0.),
        )]);
        assert_eq!(counts(&away), 2);
        let p = image.center() - vec2(0.25 * image.width(), 0.);
        ed.trace(&[p]);
        assert_eq!(ed.crop.active, 0);
        let idle = ed.input(egui::RawInput {
            time: Some(10.),
            focused: false,
            events: vec![Event::PointerGone, Event::WindowFocused(false)],
            ..Default::default()
        });
        assert_eq!(counts(&idle), 2);
        assert!(idle.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Ellipse(e) if e.center.distance(p) < 1.)));
        ed.crop.areas[0].visible = false;
        assert_eq!(counts(&ed.frame(vec![])), 0);
    }

    #[test]
    fn edit_area_caption_typing_and_history_buttons() {
        let mut ed = Editor::new();
        ed.tap("Insert");
        ed.tap("Add Text");
        ed.tap("Caption or slogan");
        ed.frame(vec![Event::Text("Sea".into())]);
        ed.frame(vec![Event::Text("side".into())]);
        assert_eq!(ed.crop.areas[0].effect.description().1, "Seaside");
        assert!(ed.label("1  Seaside").is_some());
        ed.tap_footer("Undo");
        assert_eq!(ed.crop.areas[0].effect.description().1, "Add Text");
        assert!(ed.crop.can_step_area(true));
        ed.tap_footer("Redo");
        assert_eq!(ed.crop.areas[0].effect.description().1, "Seaside");
        ed.crop.step_area(&ed.ctx, false);
        ed.crop.step_area(&ed.ctx, false);
        assert_eq!(ed.crop.areas[0].effect.description().1, "Solid Fill");
        assert!(!ed.crop.can_step_area(false));
    }

    #[test]
    fn edit_area_handle_turns_ellipse_and_keeps_photo_coordinates() {
        let mut ed = Editor::new();
        ed.crop.areas[0].rect = Rect::from_center_size(pos2(0.5, 0.5), vec2(0.5, 0.2));
        ed.crop.areas[0].effect.shape = Shape::Ellipse;
        ed.frame(vec![]);
        let image = ed
            .frame(vec![])
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Mesh(m) if m.texture_id == egui::TextureId::Managed(12345) => {
                    Some(m.calc_bounds())
                }
                _ => None,
            })
            .unwrap();
        let (_, start) = ed.crop.areas[0].knob(image, [400, 300]);
        let end = image.center() + vec2(120., 0.);
        ed.trace(&[start, end]);
        let a = &ed.crop.areas[0];
        assert!(
            (a.effect.rotation - 90.).abs() < 0.2,
            "{}",
            a.effect.rotation
        );
        assert!(a.contains([400, 300], pos2(0.5, 0.28)));
        assert!(!a.contains([400, 300], pos2(0.28, 0.5)));
        ed.crop.step_area(&ed.ctx, false);
        assert_eq!(ed.crop.areas[0].effect.rotation, 0.);
        assert!(!ed.crop.can_step_area(false));
        ed.crop.step_area(&ed.ctx, true);
        assert!((ed.crop.areas[0].effect.rotation - 90.).abs() < 0.2);
        let photo = RgbaImage::from_fn(400, 300, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let out = ed.crop.apply_areas(photo.clone());
        assert_eq!(photo[(120, 150)], out[(120, 150)]);
        assert_ne!(photo[(200, 80)], out[(200, 80)]);
    }

    #[test]
    fn locked_area_new_keeps_the_saved_shape_from_either_scope() {
        for full in [false, true] {
            let mut ed = Editor::new();
            ed.crop.areas[0].effect.shape = Shape::Ellipse;
            ed.crop.toggle_lock(0);
            let original = ed.crop.areas[0].clone();
            if full {
                ed.crop.change_scope(&ed.ctx, true);
            }
            ed.tap("New");
            let saved = usize::from(full);
            assert_eq!(ed.crop.active, saved + 1);
            assert!(!ed.crop.areas[ed.crop.active].locked);
            assert_eq!(ed.crop.drawing.as_ref().unwrap().mode, SelectionMode::New);
            ed.trace(&[pos2(400., 310.), pos2(560., 448.)]);
            assert!(ed.crop.drawing.is_none());
            assert!(ed.crop.areas[saved].locked);
            assert_eq!(ed.crop.areas[saved].rect, original.rect);
            assert!(ed.crop.areas[saved].effect.same_edit(&original.effect));
            ed.crop.step_area(&ed.ctx, false);
            assert_eq!(ed.crop.areas.len(), saved + 1);
            assert!(ed.crop.areas[saved].locked);
        }
    }

    #[test]
    fn locked_area_combine_requires_unlock_and_reuses_the_selected_area() {
        let mut ed = Editor::new();
        ed.crop.toggle_lock(0);
        ed.crop.change_scope(&ed.ctx, true);
        ed.tap("Subtract");
        assert!(ed.crop.drawing.is_none());
        assert_eq!(ed.crop.active, 1);
        assert!(ed.crop.areas[1].locked);
        let controls = ed.frame(vec![]).platform_output.accesskit_update.unwrap();
        for label in ["Add", "Subtract", "Intersect"] {
            assert!(
                controls
                    .nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(label) && node.is_disabled())
            );
        }
        ed.tap("Unlock Area");
        assert!(!ed.crop.areas[1].locked);
        ed.crop.change_scope(&ed.ctx, true);
        ed.tap("Subtract");
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.active, 1);
        assert_eq!(
            ed.crop.drawing.as_ref().unwrap().mode,
            SelectionMode::Subtract
        );
    }

    #[test]
    fn locked_area_without_an_active_effect_is_preserved_when_drawing() {
        let mut ed = Editor::new();
        ed.crop.areas[0].effect = ed.crop.areas[0].effect.fresh();
        ed.crop.areas[0].effect.shape = Shape::Ellipse;
        ed.crop.toggle_lock(0);
        let original = ed.crop.areas[0].clone();
        ed.tap("Insert");
        ed.tap("Draw");
        ed.trace(&[pos2(387., 311.), pos2(581., 413.), pos2(612., 338.)]);
        ed.tap("Done");
        assert_eq!(ed.crop.areas.len(), 2);
        assert_eq!(ed.crop.active, 1);
        assert!(ed.crop.areas[0].locked && !ed.crop.areas[1].locked);
        assert_eq!(ed.crop.areas[0].rect, original.rect);
        assert!(ed.crop.areas[0].effect.same_edit(&original.effect));
        assert_eq!(ed.crop.areas[1].effect.description().1, "Draw");
    }
}
