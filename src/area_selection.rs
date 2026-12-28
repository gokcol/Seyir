//! A draft always combines with the selection as it was at pointer-down.
//! Keep geometry in vector form until the preview or full-size render needs a mask.
use super::*;
use crate::viewer::region_effect::Shape;
use i_overlay::{
    core::{fill_rule::FillRule, overlay_rule::OverlayRule},
    float::single::SingleFloatOverlay,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SelectionMode {
    New,
    Add,
    Subtract,
    Intersect,
}

impl SelectionMode {
    pub(crate) const ALL: [(Self, Glyph, &'static str); 4] = [
        (Self::New, Glyph::NewSelection, "New"),
        (Self::Add, Glyph::AddSelection, "Add"),
        (Self::Subtract, Glyph::SubtractSelection, "Subtract"),
        (Self::Intersect, Glyph::IntersectSelection, "Intersect"),
    ];
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Rectangle,
    Ellipse,
    Polygon,
    Trace,
    Wand,
    Brush,
}

impl Tool {
    pub(super) const ALL: [(Self, Glyph, &'static str); 6] = [
        (Self::Rectangle, Glyph::Rectangle, "Rectangle"),
        (Self::Ellipse, Glyph::Ellipse, "Ellipse"),
        (Self::Polygon, Glyph::Polygon, "Polygon"),
        (Self::Trace, Glyph::Rename, "Draw"),
        (Self::Wand, Glyph::Enhance, "Magic Wand"),
        (Self::Brush, Glyph::Fill, "Selection Brush"),
    ];

    pub(super) fn is_box(self) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse)
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct SelectionDraft {
    pub(super) points: Vec<Pos2>,
    pub(super) mode: SelectionMode,
    pub(super) tool: Tool,
    pub(super) radius: u8,
    edges: bool,
    tolerance: u8,
    initial_feather: u8,
    brushed: Option<(Shape, Rect, f32)>,
    initial: Shape,
    rotation: f32,
    rect: Rect,
}

type Paths = Vec<Vec<[f64; 2]>>;
// Connected-colour search is linear in the preview size. Do it once per
// stroke, keep the transient contour out of history, and clip each new stroke.
pub(super) struct EdgeRegion {
    seed: Pos2,
    tolerance: u8,
    region: Paths,
}

fn mapped(shape: &Shape, map: impl Fn(Pos2) -> Pos2) -> Paths {
    shape
        .contours()
        .into_iter()
        .map(|path| {
            path.into_iter()
                .map(|p| {
                    let p = map(p);
                    [f64::from(p.x), f64::from(p.y)]
                })
                .collect()
        })
        .collect()
}

fn overlay(a: &Paths, b: &Paths, rule: OverlayRule) -> Paths {
    a.overlay(b, rule, FillRule::EvenOdd)
        .into_iter()
        .flatten()
        .collect()
}

// Sample on the same bounded, oriented bitmap used by Edit Area. Mark on
// enqueue so a uniform sky still needs only one visit per pixel.
fn contiguous(image: &image::RgbaImage, point: Pos2, tolerance: u8) -> Vec<Vec<Pos2>> {
    use i_overlay::float::simplify::SimplifyShape;
    let (w, h) = image.dimensions();
    let index = |x: u32, y: u32| (y * w + x) as usize;
    let sx = (point.x * w as f32) as u32;
    let sy = (point.y * h as f32) as u32;
    let seed = (sx.min(w - 1), sy.min(h - 1));
    let base = image[seed].0;
    let limit = (tolerance as f32 * 2.55).powi(2) * 3.;
    let mut state = vec![0u8; (w * h) as usize];
    let mut queue = vec![seed];
    state[index(seed.0, seed.1)] = 1;
    while let Some((x, y)) = queue.pop() {
        let pixel = image[(x, y)].0;
        let distance = (0..3)
            .map(|i| (pixel[i] as f32 - base[i] as f32).powi(2))
            .sum::<f32>();
        if (pixel[3] == 0) != (base[3] == 0) || (pixel[3] != 0 && distance > limit) {
            continue;
        }
        state[index(x, y)] = 2;
        for (i, j) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if i < w && j < h && state[index(i, j)] == 0 {
                state[index(i, j)] = 1;
                queue.push((i, j));
            }
        }
    }
    // Adjacent runs share an edge. Collapse them to the outer contour and holes.
    let mut runs: Paths = Vec::new();
    for y in 0..h {
        let mut x = 0;
        while x < w {
            if state[index(x, y)] != 2 {
                x += 1;
                continue;
            }
            let start = x;
            while x < w && state[index(x, y)] == 2 {
                x += 1;
            }
            let [a, b, c, d] = [start, x, y, y + 1].map(f64::from);
            runs.push(vec![[a, c], [b, c], [b, d], [a, d]]);
        }
    }
    normalized(
        runs.simplify_shape(FillRule::EvenOdd).into_iter().flatten(),
        [w, h],
    )
}

fn normalized(paths: impl Iterator<Item = Vec<[f64; 2]>>, size: [u32; 2]) -> Vec<Vec<Pos2>> {
    paths
        .map(|line| {
            line.into_iter()
                .map(|[x, y]| pos2(x as f32 / size[0] as f32, y as f32 / size[1] as f32))
                .collect()
        })
        .collect()
}
fn stroke(points: &[Pos2], size: [u32; 2], radius: u8) -> Vec<Vec<Pos2>> {
    use i_overlay::mesh::float::{
        stroke::offset::StrokeOffset,
        style::{LineCap, LineJoin, StrokeStyle},
    };
    let mut path: Vec<_> = points
        .iter()
        .map(|p| [p.x as f64 * size[0] as f64, p.y as f64 * size[1] as f64])
        .collect();
    let r = f64::from(radius) * size[0].min(size[1]) as f64 / 1000.;
    if path.len() == 1 {
        path.push([path[0][0] + r * 0.001, path[0][1]]);
    }
    let style = StrokeStyle::new(2. * r)
        .start_cap(LineCap::Round(0.2))
        .end_cap(LineCap::Round(0.2))
        .line_join(LineJoin::Round(0.2));
    normalized(path.stroke(style, false).into_iter().flatten(), size)
}

// Change boundaries in photo pixels (not fractions of a non-square frame).
pub(super) fn refine(area: &mut Area, size: [u32; 2], step: i32) {
    use i_overlay::mesh::float::{
        stroke::offset::StrokeOffset,
        style::{LineJoin, StrokeStyle},
    };
    let fixed = area.effect.has_insert() || !area.effect.mask.empty();
    let frame = area.fitted(size);
    let subject = mapped(&area.effect.shape, |p| {
        if fixed {
            p
        } else {
            area.map_point(size, frame.min + p.to_vec2() * frame.size(), false)
        }
    });
    let limit = mapped(&Shape::Rectangle, |p| p);
    let result = if step == 0 {
        overlay(&limit, &subject, OverlayRule::Difference)
    } else {
        if subject.is_empty() {
            return;
        }
        let scale = if fixed { frame.size() } else { Vec2::splat(1.) };
        let [w, h] = [
            size[0] as f64 * scale.x as f64,
            size[1] as f64 * scale.y as f64,
        ];
        let mut scaled = subject.clone();
        for [x, y] in scaled.iter_mut().flatten() {
            *x *= w;
            *y *= h;
        }
        // An extra round join at every existing arc vertex doubles the path
        // on repeated offsets. Preserve smooth joins and cap acute miters.
        let style =
            StrokeStyle::new(2. * (w.min(h) * 0.005).max(1.)).line_join(LineJoin::Miter(1.));
        let mut edges: Paths = scaled.stroke(style, true).into_iter().flatten().collect();
        for [x, y] in edges.iter_mut().flatten() {
            *x /= w;
            *y /= h;
        }
        let expanded = overlay(
            &subject,
            &edges,
            if step > 0 {
                OverlayRule::Union
            } else {
                OverlayRule::Difference
            },
        );
        // Coalesce subpixel steps before another expansion or contraction.
        let mut clipped = overlay(&limit, &expanded, OverlayRule::Intersect);
        for [x, y] in clipped.iter_mut().flatten() {
            *x = (*x * w * 32.).round() / (w * 32.);
            *y = (*y * h * 32.).round() / (h * 32.);
        }
        use i_overlay::float::simplify::SimplifyShape;
        clipped
            .simplify_shape(FillRule::EvenOdd)
            .into_iter()
            .flatten()
            .collect()
    };
    set_paths(area, result, fixed);
}

impl SelectionDraft {
    fn restore(&self, area: &mut Area) {
        area.rect = self.rect;
        area.effect.shape = self.initial.clone();
        area.effect.rotation = self.rotation;
    }

    // The operand is in photo coordinates, including for a rotated insert.
    pub(super) fn update(&self, area: &mut Area, size: [u32; 2], cache: &mut Option<EdgeRegion>) {
        if let Some((shape, rect, rotation)) = &self.brushed {
            area.effect.shape = shape.clone();
            area.rect = *rect;
            area.effect.rotation = *rotation;
        } else {
            self.restore(area);
        }
        let (shape, bounds) = if matches!(self.tool, Tool::Wand | Tool::Brush) {
            let Some(&point) = self.points.first() else {
                return;
            };
            let paths = if self.tool == Tool::Wand {
                contiguous(area.effect.sample_image(), point, self.tolerance)
            } else {
                let brush = stroke(&self.points, size, self.radius);
                if self.edges {
                    let paths = |p: Vec<Vec<Pos2>>| mapped(&Shape::Combined(p.into()), |p| p);
                    if cache
                        .as_ref()
                        .is_none_or(|c| c.seed != point || c.tolerance != self.tolerance)
                    {
                        *cache = Some(EdgeRegion {
                            seed: point,
                            tolerance: self.tolerance,
                            region: paths(contiguous(
                                area.effect.sample_image(),
                                point,
                                self.tolerance,
                            )),
                        });
                    }
                    let region = &cache.as_ref().unwrap().region;
                    normalized(
                        overlay(&paths(brush), region, OverlayRule::Intersect).into_iter(),
                        [1, 1],
                    )
                } else {
                    brush
                }
            };
            if paths.is_empty() {
                return;
            }
            (
                Shape::Combined(paths.into()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            )
        } else if self.tool.is_box() {
            let [a, b] = self.points.as_slice() else {
                return;
            };
            let rect = Rect::from_two_pos(*a, *b);
            if !rect.is_positive() {
                return;
            }
            (
                if self.tool == Tool::Ellipse {
                    Shape::Ellipse
                } else {
                    Shape::Rectangle
                },
                rect,
            )
        } else {
            let Some((Shape::Polygon(points), rect)) = Shape::polygon(&self.points) else {
                return;
            };
            let shape = if self.tool == Tool::Trace {
                Shape::Freehand(points)
            } else {
                Shape::Polygon(points)
            };
            (shape, rect)
        };

        let fixed = area.effect.has_insert() || !area.effect.mask.empty();
        if self.mode == SelectionMode::New && !fixed && !matches!(shape, Shape::Combined(_)) {
            area.effect.shape = shape;
            area.rect = bounds;
            area.effect.rotation = 0.;
            return;
        }
        let original = area.fitted(size);
        let subject = mapped(&area.effect.shape, |p| {
            if fixed {
                p
            } else {
                area.map_point(size, original.min + p.to_vec2() * original.size(), false)
            }
        });
        let operand = mapped(&shape, |p| {
            let at = bounds.min + p.to_vec2() * bounds.size();
            if fixed {
                ((area.map_point(size, at, true) - original.min) / original.size()).to_pos2()
            } else {
                at
            }
        });
        // Preserve editable vertices for a new polygon within a pasted item.
        if fixed
            && self.mode == SelectionMode::New
            && self.tool == Tool::Polygon
            && operand[0].iter().flatten().all(|v| (0.0..=1.0).contains(v))
        {
            area.effect.shape = Shape::Polygon(
                operand[0]
                    .iter()
                    .map(|&[x, y]| pos2(x as f32, y as f32))
                    .collect(),
            );
            return;
        }
        let mut result = match self.mode {
            SelectionMode::New => operand,
            SelectionMode::Add => overlay(&subject, &operand, OverlayRule::Union),
            SelectionMode::Subtract => overlay(&subject, &operand, OverlayRule::Difference),
            SelectionMode::Intersect => overlay(&subject, &operand, OverlayRule::Intersect),
        };
        // Clip crossing edges geometrically. Clamping individual vertices would
        // distort ellipses or create spurious edges across a rotated photograph.
        if result
            .iter()
            .flatten()
            .flatten()
            .any(|v| !(0.0..=1.0).contains(v))
        {
            result = overlay(
                &result,
                &mapped(&Shape::Rectangle, |p| p),
                OverlayRule::Intersect,
            );
        }
        // Keep the original shape, rotation and undo branch on a no-op.
        if self.mode != SelectionMode::New
            && overlay(&subject, &result, OverlayRule::Xor).is_empty()
        {
            return;
        }
        set_paths(area, result, fixed);
    }
}
pub(super) fn set_paths(area: &mut Area, result: Paths, fixed: bool) {
    let mut paths: Vec<Vec<Pos2>> = result
        .into_iter()
        .map(|path| {
            path.into_iter()
                .map(|[x, y]| pos2(x as f32, y as f32))
                .collect()
        })
        .collect();
    if !fixed && !paths.is_empty() {
        let mut rect = Rect::NOTHING;
        for &p in paths.iter().flatten() {
            rect.extend_with(p);
        }
        if rect.is_positive() {
            for p in paths.iter_mut().flatten() {
                *p = ((*p - rect.min) / rect.size()).to_pos2();
            }
            area.rect = rect;
            area.effect.rotation = 0.;
        } else {
            paths.clear();
        }
    }
    area.effect.shape = Shape::Combined(paths.into());
}

impl CropSelection {
    pub(super) fn arm_selection(&mut self, mode: SelectionMode) {
        let tool = if matches!(self.areas[self.active].effect.shape, Shape::Ellipse) {
            Tool::Ellipse
        } else {
            Tool::Rectangle
        };
        self.start_selection(mode, tool);
    }

    pub(super) fn selection_controls(&mut self, ui: &mut egui::Ui, size: [u32; 2]) {
        let draft = self.drawing.as_ref().unwrap();
        let mut mode = draft.mode;
        let mut tool = draft.tool;
        let has_points = !draft.points.is_empty() || draft.brushed.is_some();
        ui.set_max_width(ui.available_width().min(628.));
        let accent = ui.visuals().selection.stroke.color;
        egui::Frame::new()
            .inner_margin(3)
            .corner_radius(10)
            .fill(ui.visuals().window_fill().lerp_to_gamma(accent, 0.06))
            .show(ui, |ui| {
                ui.columns(4, |columns| {
                    for ((item, icon, label), column) in SelectionMode::ALL.into_iter().zip(columns)
                    {
                        if column
                            .add(
                                ActionButton::row(icon, tr(label))
                                    .toggle(mode == item)
                                    .illustrated(),
                            )
                            .clicked()
                        {
                            mode = item;
                        }
                    }
                });
            });
        for row in Tool::ALL.chunks(3) {
            ui.columns(3, |columns| {
                for (&(item, icon, label), column) in row.iter().zip(columns) {
                    if column
                        .add_enabled(
                            !has_points || item == tool,
                            ActionButton::row(icon, tr(label)).toggle(tool == item),
                        )
                        .clicked()
                    {
                        tool = item;
                    }
                }
            });
        }
        if mode != draft.mode || tool != draft.tool {
            let draft = self.drawing.as_mut().unwrap();
            draft.mode = mode;
            draft.tool = tool;
            self.last_polygon_click = None;
            self.update_selection(size);
            if !has_points {
                self.history.reset_draft();
            }
        }
        if matches!(tool, Tool::Brush | Tool::Wand) {
            let draft = self.drawing.as_mut().unwrap();
            let changed = ui
                .horizontal(|ui| {
                    let slider = if tool == Tool::Wand {
                        ui.label(tr("Tolerance"));
                        egui::Slider::new(&mut draft.tolerance, 0..=100).suffix("%")
                    } else {
                        ui.label(tr("Brush size"));
                        egui::Slider::new(&mut draft.radius, 2..=100)
                    };
                    theme::adjustment_slider(ui, slider, 155.).changed()
                })
                .inner;
            if changed {
                self.update_selection(size);
            }
            if tool == Tool::Brush {
                let d = self.drawing.as_mut().unwrap();
                let mut refresh = ui.checkbox(&mut d.edges, tr("Follow edges")).changed();
                if d.edges {
                    refresh |= ui
                        .add(
                            egui::Slider::new(&mut d.tolerance, 0..=100)
                                .text(tr("Tolerance"))
                                .suffix("%"),
                        )
                        .changed();
                }
                if refresh {
                    self.update_selection(size);
                }
                self.areas[self.active].effect.feather_control(ui);
            }
        }
        let hint = match tool {
            Tool::Wand => "Click a color in the photo.",
            Tool::Trace => "Trace around an area and release to close the shape.",
            Tool::Polygon => "Click to add points. Double-click to finish.",
            _ => "Drag on the photo to select an area.",
        };
        ui.label(egui::RichText::new(tr(hint)).weak());
    }

    pub(super) fn selection_actions(&mut self, ui: &mut egui::Ui) {
        let draft = self.drawing.as_ref().unwrap();
        let (undo, ready) = match draft.tool {
            Tool::Polygon => (
                Some("Undo point"),
                Some(Shape::polygon(&draft.points).is_some()),
            ),
            Tool::Brush | Tool::Wand => (
                Some("Undo"),
                Some(
                    draft.brushed.is_some()
                        || (draft.tool == Tool::Wand && !draft.points.is_empty()),
                ),
            ),
            _ => (None, None),
        };
        let (_, icon, label) = SelectionMode::ALL
            .into_iter()
            .find(|(item, _, _)| *item == draft.mode)
            .unwrap();
        let backspace =
            draft.tool == Tool::Polygon && ui.input(|i| i.key_pressed(egui::Key::Backspace));
        let empty = self.areas[self.active].effect.shape.empty();
        let target = if empty {
            tr("Empty selection").to_owned()
        } else {
            format!("{} {}", tr("Selected Area"), self.area_number(self.active))
        };
        let (accept, cancel) = self.draft_buttons(ui, undo, ready, |ui| {
            if ui.available_width() < 20. {
                return;
            }
            let (_, rect) = ui.allocate_space(Vec2::splat(20.));
            crate::viewer::panel_ui::glyph(ui, rect, icon, ui.visuals().selection.stroke.color);
            let text = format!("{}  ·  {target}", tr(label));
            let ink = if empty {
                ui.visuals().warn_fg_color
            } else {
                ui.visuals().text_color()
            };
            ui.add(egui::Label::new(egui::RichText::new(text).color(ink)).truncate());
        });
        if cancel {
            self.stop_selection(true);
        } else if backspace {
            self.step_area(ui.ctx(), false);
        } else if accept || (ready == Some(true) && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            self.stop_selection(false);
        }
    }

    pub(super) fn start_selection(&mut self, mode: SelectionMode, tool: Tool) {
        if self.areas.get(self.active).is_some_and(|a| a.fixed()) {
            return;
        }
        let area = &mut self.areas[self.active];
        area.effect.stop_picking();
        self.modify = Default::default();
        self.last_polygon_click = None;
        self.drawing = Some(SelectionDraft {
            points: Vec::new(),
            mode,
            tool,
            edges: self.edges,
            radius: self.brush_radius,
            tolerance: self.wand_tolerance,
            initial_feather: area.effect.feather,
            brushed: None,
            initial: area.effect.shape.clone(),
            rotation: area.effect.rotation,
            rect: area.rect,
        });
        self.drag = None;
        self.vertex = None;
    }

    // Keep the brush active for multiple strokes. The draft history records
    // individual strokes, but Done creates a single selection edit.
    pub(super) fn finish_brush_stroke(&mut self) {
        self.edge_cache = None;
        let area = &self.areas[self.active];
        let draft = self.drawing.as_mut().unwrap();
        draft.brushed = Some((area.effect.shape.clone(), area.rect, area.effect.rotation));
        draft.points.clear();
        if draft.mode == SelectionMode::New {
            draft.mode = SelectionMode::Add;
        }
    }

    pub(super) fn stop_selection(&mut self, cancel: bool) {
        self.edge_cache = None;
        if let Some(draft) = self.drawing.take() {
            if cancel {
                let area = &mut self.areas[self.active];
                draft.restore(area);
                area.effect.feather = draft.initial_feather;
            } else {
                self.edges = draft.edges;
                self.brush_radius = draft.radius;
                self.wand_tolerance = draft.tolerance;
            }
        }
        self.last_polygon_click = None;
        self.drag = None;
    }

    pub(super) fn update_selection(&mut self, size: [u32; 2]) {
        if let Some(draft) = &self.drawing {
            draft.update(&mut self.areas[self.active], size, &mut self.edge_cache);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::region_effect::Mode;
    use image::{Rgba, RgbaImage};

    const SIZE: [u32; 2] = [160, 120];

    fn editor(ctx: &egui::Context) -> CropSelection {
        let mut editor = CropSelection::new(0.);
        editor
            .set_effect(RegionEffect::new(ctx, &RgbaImage::new(160, 120), 0., Mode::Fill).unwrap());
        editor.begin_history();
        editor
    }

    fn select(
        editor: &mut CropSelection,
        ctx: &egui::Context,
        mode: SelectionMode,
        tool: Tool,
        points: &[Pos2],
    ) {
        editor.start_selection(mode, tool);
        editor.record_history(ctx);
        editor
            .drawing
            .as_mut()
            .unwrap()
            .points
            .extend_from_slice(points);
        editor.update_selection(SIZE);
        editor.stop_selection(false);
        editor.record_history(ctx);
    }

    #[test]
    fn cancelling_brush_preserves_softness_and_the_previous_tool_settings() {
        let mut edit = editor(&egui::Context::default());
        edit.areas[0].effect.feather = 7;
        edit.start_selection(SelectionMode::Add, Tool::Brush);
        edit.drawing.as_mut().unwrap().radius = 42;
        edit.stop_selection(false);
        edit.start_selection(SelectionMode::Subtract, Tool::Brush);
        edit.drawing.as_mut().unwrap().radius = 17;
        edit.areas[0].effect.feather = 73;
        edit.stop_selection(true);
        edit.start_selection(SelectionMode::Add, Tool::Brush);
        assert_eq!(edit.drawing.as_ref().unwrap().radius, 42);
        assert_eq!(edit.areas[0].effect.feather, 7);
    }

    #[test]
    fn edge_aware_brush_stops_at_the_first_color_boundary() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        let pixels = RgbaImage::from_fn(160, 120, |x, _| {
            if x < 80 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        e.set_effect(RegionEffect::new(&ctx, &pixels, 0., Mode::Fill).unwrap());
        e.begin_history();
        e.edges = true;
        e.brush_radius = 60;
        select(
            &mut e,
            &ctx,
            SelectionMode::New,
            Tool::Brush,
            &[pos2(0.3, 0.5), pos2(0.7, 0.5)],
        );
        assert!(e.areas[0].contains(SIZE, pos2(0.4, 0.5)));
        assert!(!e.areas[0].contains(SIZE, pos2(0.6, 0.5)));
    }

    #[test]
    fn wand_selects_only_connected_colours_at_the_chosen_tolerance() {
        let red = image::Rgba([255, 0, 0, 255]);
        let mut img = RgbaImage::from_pixel(10, 10, red);
        for y in 0..10 {
            img[(5, y)] = image::Rgba([0, 0, 255, 255]);
        }
        img[(2, 2)] = image::Rgba([246, 0, 0, 255]);
        let unit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        for tolerance in [0, 10] {
            let shape = Shape::Combined(contiguous(&img, pos2(0., 0.), tolerance).into());
            assert!(shape.contains(unit, pos2(0.15, 0.25)));
            assert_eq!(shape.contains(unit, pos2(0.25, 0.25)), tolerance > 0);
            assert!(!shape.contains(unit, pos2(0.85, 0.25)));
        }
    }

    #[test]
    fn a_soft_eraser_and_gradient_keep_their_original_frame_on_refinement() {
        let ctx = egui::Context::default();
        let mut edit = editor(&ctx);
        let before = edit.areas[0].rect;
        edit.areas[0].effect.mask.dab(pos2(0.46, 0.33), 15);
        edit.areas[0].effect.mask.gradient = Some(60);
        let mask = edit.areas[0].effect.mask.clone();
        for operation in [-1, 1, 0, 0] {
            refine(&mut edit.areas[0], SIZE, operation);
            assert_eq!(edit.areas[0].rect, before);
            assert!(edit.areas[0].effect.mask == mask);
        }
        for mode in [SelectionMode::Subtract, SelectionMode::Add] {
            select(
                &mut edit,
                &ctx,
                mode,
                Tool::Brush,
                &[pos2(0.25, 0.4), pos2(0.35, 0.5)],
            );
            assert_eq!(edit.areas[0].rect, before);
            assert!(edit.areas[0].effect.mask == mask);
        }
    }

    #[test]
    fn brush_invert_expand_shrink_and_undo_on_overlaps() {
        let ctx = egui::Context::default();
        let mut edit = editor(&ctx);
        let inside = |e: &CropSelection, x: f32, y: f32| {
            let a = &e.areas[0];
            a.effect.shape.contains(a.rect, pos2(x, y))
        };
        select(
            &mut edit,
            &ctx,
            SelectionMode::New,
            Tool::Brush,
            &[pos2(0.2, 0.5), pos2(0.8, 0.5)],
        );
        assert!(inside(&edit, 0.5, 0.5));
        assert!(!inside(&edit, 0.5, 0.3));
        for _ in 0..20 {
            refine(&mut edit.areas[0], SIZE, 1);
            assert!(
                edit.areas[0]
                    .effect
                    .shape
                    .contours()
                    .iter()
                    .map(Vec::len)
                    .sum::<usize>()
                    < 1024
            );
        }
        edit.record_history(&ctx);
        assert!(inside(&edit, 0.5, 0.38));
        for _ in 0..20 {
            refine(&mut edit.areas[0], SIZE, -1);
        }
        edit.record_history(&ctx);
        assert!(!inside(&edit, 0.5, 0.38));
        refine(&mut edit.areas[0], SIZE, 0);
        edit.record_history(&ctx);
        assert!(inside(&edit, 0.5, 0.38) && !inside(&edit, 0.5, 0.5));
        edit.step_area(&ctx, false);
        assert!(inside(&edit, 0.5, 0.5));
        edit.step_area(&ctx, true);
        assert!(!inside(&edit, 0.5, 0.5));
        select(
            &mut edit,
            &ctx,
            SelectionMode::Add,
            Tool::Brush,
            &[pos2(0.5, 0.5)],
        );
        assert!(inside(&edit, 0.5, 0.5));
        select(
            &mut edit,
            &ctx,
            SelectionMode::Subtract,
            Tool::Brush,
            &[pos2(0.5, 0.5)],
        );
        assert!(!inside(&edit, 0.5, 0.5));
    }

    #[test]
    fn edit_area_selection_islands_holes_and_empty_intersection_round_trip() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        let before = RgbaImage::from_pixel(160, 120, Rgba([247, 7, 112, 255]));
        select(
            &mut e,
            &ctx,
            SelectionMode::New,
            Tool::Rectangle,
            &[pos2(0.05, 0.1), pos2(0.5, 0.9)],
        );
        select(
            &mut e,
            &ctx,
            SelectionMode::Add,
            Tool::Ellipse,
            &[pos2(0.6, 0.15), pos2(0.95, 0.85)],
        );
        select(
            &mut e,
            &ctx,
            SelectionMode::Subtract,
            Tool::Polygon,
            &[pos2(0.15, 0.4), pos2(0.45, 0.4), pos2(0.3, 0.8)],
        );
        select(
            &mut e,
            &ctx,
            SelectionMode::Intersect,
            Tool::Trace,
            &[pos2(0., 0.3), pos2(1., 0.3), pos2(1., 1.), pos2(0., 1.)],
        );
        let image = e.apply_areas(before.clone());
        let area = &e.areas[0];
        let tint = area.effect.shape.tint_image([144, 72]);
        for (x, y, inside) in [
            (20, 50, true),
            (45, 60, false),
            (115, 60, true),
            (115, 30, false),
            (86, 60, false),
            (148, 102, false),
        ] {
            let p = pos2((x as f32 + 0.5) / 160., (y as f32 + 0.5) / 120.);
            assert_eq!(area.contains(SIZE, p), inside, "hit at {x} {y}");
            assert_eq!(image[(x, y)] != before[(x, y)], inside, "pixels at {x} {y}");
            let t = (p - area.rect.min) / area.rect.size();
            if (0.0..1.0).contains(&t.x) && (0.0..1.0).contains(&t.y) {
                assert_eq!(
                    tint[((t.x * 144.) as usize, (t.y * 72.) as usize)].a() > 128,
                    inside
                );
            }
        }
        assert_eq!(e.areas.len(), 1);
        select(
            &mut e,
            &ctx,
            SelectionMode::Intersect,
            Tool::Rectangle,
            &[pos2(0., 0.), pos2(0.5, 0.1)],
        );
        assert!(e.areas[0].effect.shape.empty());
        assert_eq!(e.pending_crop(SIZE), (false, None));
        assert_eq!(e.apply_areas(before.clone()), before);
        e.step_area(&ctx, false);
        assert_eq!(e.apply_areas(before.clone()), image);
        e.step_area(&ctx, true);
        select(
            &mut e,
            &ctx,
            SelectionMode::Add,
            Tool::Rectangle,
            &[pos2(0.1, 0.1), pos2(0.9, 0.9)],
        );
        assert!(e.areas[0].contains(SIZE, pos2(0.5, 0.5)));
        select(
            &mut e,
            &ctx,
            SelectionMode::Subtract,
            Tool::Rectangle,
            &[pos2(0., 0.), pos2(1., 1.)],
        );
        assert_eq!(e.apply_areas(before.clone()), before);
    }

    #[test]
    fn edit_area_selection_clips_rotated_inserts_without_reframing() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        e.paste(
            &ctx,
            Ok(RgbaImage::from_fn(60, 36, |x, y| {
                Rgba([x as u8, y as u8, 163, 255])
            })),
        );
        e.areas[0].effect.rotation = 34.;
        e.record_history(&ctx);
        let original_rect = e.areas[0].fitted(SIZE);
        let photo = RgbaImage::new(160, 120);
        let original = e.apply_areas(photo.clone());
        select(
            &mut e,
            &ctx,
            SelectionMode::Subtract,
            Tool::Ellipse,
            &[pos2(0.44, 0.44), pos2(0.56, 0.56)],
        );
        let cut = e.apply_areas(photo.clone());
        assert_eq!(cut[(80, 60)][3], 0);
        assert_eq!(cut[(65, 51)], original[(65, 51)]);
        assert_eq!(cut[(65, 51)][3], 255);
        assert_eq!(e.areas[0].effect.rotation, 34.);
        assert_eq!(e.areas[0].fitted(SIZE), original_rect);
        select(
            &mut e,
            &ctx,
            SelectionMode::Add,
            Tool::Rectangle,
            &[pos2(0., 0.), pos2(1., 1.)],
        );
        assert_eq!(e.apply_areas(photo.clone()), original);
        e.step_area(&ctx, false);
        assert_eq!(e.apply_areas(photo), cut);
    }

    #[test]
    fn edit_area_selection_many_overlaps_keep_masks_independent() {
        let ctx = egui::Context::default();
        let mut e = editor(&ctx);
        let base = RgbaImage::new(160, 120);
        for i in 0..64 {
            if i != 0 {
                e.add_area(true);
            }
            let area = &mut e.areas[i];
            area.rect = CropSelection::default_area().translate(vec2(0.001 * i as f32, 0.));
            area.effect.rotation = (i * 7) as f32;
            area.effect.shape = Shape::Rectangle;
            area.effect.paste(
                &ctx,
                Ok(RgbaImage::from_pixel(8, 6, Rgba([i as u8, 163, 55, 180]))),
            );
            select(
                &mut e,
                &ctx,
                SelectionMode::Subtract,
                Tool::Ellipse,
                &[pos2(0.42, 0.4), pos2(0.58, 0.6)],
            );
        }
        let before = e.apply_areas(base.clone());
        assert_eq!(before[(80, 60)][3], 0);
        let active = 23;
        e.activate(active);
        e.record_history(&ctx);
        for n in 0..40 {
            let x = 0.445 + (n % 10) as f32 * 0.01;
            let y = 0.45 + (n / 10) as f32 * 0.022;
            select(
                &mut e,
                &ctx,
                SelectionMode::Add,
                Tool::Rectangle,
                &[pos2(x, y), pos2(x + 0.018, y + 0.034)],
            );
        }
        e.prepare_areas(&ctx, SIZE);
        let after = e.apply_areas(base.clone());
        assert_eq!(after[(80, 60)], Rgba([active as u8, 163, 55, 180]));
        for (i, a) in e.areas.iter().enumerate() {
            assert_eq!(a.contains(SIZE, pos2(0.5, 0.5)), i == active);
        }
        for _ in 0..40 {
            e.step_area(&ctx, false);
        }
        assert_eq!(e.apply_areas(base.clone()), before);
        for _ in 0..40 {
            e.step_area(&ctx, true);
        }
        assert_eq!(e.apply_areas(base), after);
    }
}
