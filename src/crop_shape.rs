//! Regular Crop shares Edit Area's vector geometry. Only the closed outline
//! belongs to the recipe. The live pointer path and preview stay in the dialog.
use super::*;
use crate::viewer::region_effect::Shape;

const MAX_POINTS: usize = 4096;
pub(super) struct Preview {
    mask: CropMask,
    size: [u32; 2],
    dark: bool,
    texture: egui::TextureHandle,
}

pub(super) fn valid(shape: &Shape, selection: Option<Rect>, preset: Preset) -> bool {
    match shape {
        Shape::Rectangle | Shape::Ellipse => true,
        Shape::Polygon(points) | Shape::Freehand(points) => {
            let unit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            selection.is_some()
                && preset == Preset::Free
                && points.len() <= MAX_POINTS
                && points.iter().all(|p| unit.contains(*p))
                && Shape::polygon(points).is_some()
        }
        Shape::Combined(_) => false,
    }
}

impl CropSelection {
    pub(super) fn is_path_crop(&self) -> bool {
        matches!(*self.crop_shape, Shape::Polygon(_) | Shape::Freehand(_))
    }

    pub(super) fn shape_hint(&self) -> &'static str {
        if self.selection.is_some() && self.path.is_empty() {
            return "Drag to move. Drag a corner to resize.";
        }
        match *self.crop_shape {
            Shape::Polygon(_) => "Click to add points. Double-click to finish.",
            Shape::Freehand(_) => "Trace around an area and release to close the shape.",
            _ => "Drag to select an area.",
        }
    }

    fn set_crop_shape(&mut self, shape: Shape) {
        self.crop_shape = Arc::new(shape);
        self.cutout = None;
        self.drag = None;
        self.path.clear();
        self.last_polygon_click = None;
        self.horizon = false;
        if self.is_path_crop() {
            self.selection = None;
            self.preset = Preset::Free;
        }
    }

    pub(super) fn crop_tools(&mut self, ui: &mut egui::Ui) {
        let choices = [
            (Shape::Rectangle, Glyph::Rectangle, "Rectangle"),
            (Shape::Ellipse, Glyph::Ellipse, "Ellipse"),
            (Shape::Polygon(Vec::new()), Glyph::Polygon, "Polygon"),
            (Shape::Freehand(Vec::new()), Glyph::Lasso, "Lasso"),
        ];
        let buttons = choices.map(|(shape, glyph, label)| {
            let active =
                std::mem::discriminant(&shape) == std::mem::discriminant(self.crop_shape.as_ref());
            (shape, ActionButton::new(glyph, label).toggle(active))
        });
        let width: f32 = buttons
            .iter()
            .map(|(_, b)| b.width(ui) + ui.spacing().item_spacing.x)
            .sum();
        let polygon = matches!(*self.crop_shape, Shape::Polygon(_));
        let compact = ui.available_width() < width + 145.;
        ui.horizontal_wrapped(|ui| {
            // Keep the image stationary when the two polygon controls appear.
            if compact {
                ui.spacing_mut().item_spacing.x = 3.;
            }
            for (shape, button) in buttons {
                if ui.add(button.compact(compact)).clicked()
                    && std::mem::discriminant(&shape)
                        != std::mem::discriminant(self.crop_shape.as_ref())
                {
                    self.set_crop_shape(shape);
                }
            }
            if polygon && !self.path.is_empty() {
                if ui
                    .add(ActionButton::new(Glyph::Undo, "Undo point").compact(true))
                    .clicked()
                {
                    self.path.pop();
                }
                if ui
                    .add_enabled(
                        Shape::polygon(&self.path).is_some(),
                        ActionButton::new(Glyph::Check, "Done").compact(compact),
                    )
                    .clicked()
                {
                    self.close_path();
                }
            } else if *self.crop_shape != Shape::Rectangle
                && ui.available_size_before_wrap().x > 200.
            {
                ui.weak(format!("{} · PNG / WebP", tr("Transparency")));
            }
        });
    }

    fn close_path(&mut self) -> bool {
        let Some((Shape::Polygon(v), bounds)) = Shape::polygon(&self.path) else {
            return false;
        };
        self.crop_shape = Arc::new(if matches!(*self.crop_shape, Shape::Freehand(_)) {
            Shape::Freehand(v)
        } else {
            Shape::Polygon(v)
        });
        self.selection = Some(bounds);
        self.path.clear();
        self.cutout = None;
        true
    }

    fn trace_point(&mut self, point: Pos2, scale: Vec2) {
        if self
            .path
            .last()
            .is_none_or(|last| ((point - *last) * scale).length_sq() >= 1.)
        {
            if self.path.len() == MAX_POINTS {
                // Decimate a long stroke instead of discarding the end of the gesture.
                self.path = self.path.iter().copied().step_by(2).collect();
            }
            self.path.push(point);
        }
    }

    pub(super) fn crop_path_input(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        image: Rect,
        frame: &CropFrame,
    ) -> bool {
        if !ui.is_enabled() || !frame.limit.is_positive() {
            return true;
        }
        if self.drag.is_some() {
            return false;
        }
        let polygon = matches!(*self.crop_shape, Shape::Polygon(_));
        if !self.path.is_empty() {
            let pressed = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if pressed(egui::Key::Escape) {
                self.path.clear();
                return true;
            }
            if polygon && pressed(egui::Key::Backspace) {
                self.path.pop();
                return true;
            }
            if polygon && pressed(egui::Key::Enter) {
                self.close_path();
                return true;
            }
        }
        let normalize = |p| to_image(image, p).clamp(frame.limit.min, frame.limit.max);
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.hover_pos());
        if self.path.is_empty()
            && let Some(rect) = self.current_selection(frame)
            && origin.is_some_and(|p| {
                corner_at(rect, image, p, 0.).is_some()
                    || self.crop_shape.contains(rect, normalize(p))
            })
        {
            return false;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if polygon {
            if response.clicked_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                let point = normalize(p);
                let distance = |q: &Pos2| ((point - *q) * image.size()).length();
                // Consecutive rapid clicks on different vertices must not
                // count as a double-click, even on a small image.
                let now = ui.input(|i| i.time);
                let delay = ui.ctx().options(|o| o.input_options.max_double_click_delay);
                let repeat = self
                    .last_polygon_click
                    .replace((p, now))
                    .is_some_and(|(last, t)| now - t < delay && p.distance(last) < 7.);
                if self.path.len() >= 3
                    && (distance(&self.path[0]) <= 8.
                        || (repeat && self.path.last().is_some_and(|q| distance(q) < 7.)))
                {
                    self.close_path();
                } else if self.path.len() < MAX_POINTS
                    && self.path.last().is_none_or(|last| distance(last) > 1.)
                {
                    self.path.push(point);
                }
            }
        } else {
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = origin
            {
                self.path.clear();
                self.path.push(normalize(p));
            }
            if !self.path.is_empty() {
                if let Some(p) = response.interact_pointer_pos() {
                    self.trace_point(normalize(p), image.size());
                }
                if response.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
                    self.close_path();
                    self.path.clear();
                }
            }
        }
        true
    }

    pub(super) fn draw_crop_path(&self, ui: &egui::Ui, image: Rect, hover: Option<Pos2>) {
        let painter = ui.painter().with_clip_rect(image);
        let mut points: Vec<_> = self
            .path
            .iter()
            .map(|v| image.min + v.to_vec2() * image.size())
            .collect();
        let polygon = matches!(*self.crop_shape, Shape::Polygon(_));
        if polygon && let Some(pos) = hover {
            points.push(pos);
        }
        let first = points[0];
        if points.len() > 2 {
            painter.line_segment(
                [*points.last().unwrap(), first],
                (1., Color32::from_white_alpha(160)),
            );
        }
        painter.add(egui::Shape::line(
            points.clone(),
            (3., Color32::from_black_alpha(170)),
        ));
        painter.add(egui::Shape::line(points.clone(), (1.3, Color32::WHITE)));
        if polygon {
            for (i, &point) in points.iter().take(self.path.len()).enumerate() {
                painter.circle(
                    point,
                    if i == 0 { 5. } else { 3. },
                    ui.visuals().selection.stroke.color,
                    (1.5, Color32::WHITE),
                );
            }
        }
    }

    pub(super) fn draw_mask(&mut self, ui: &egui::Ui, image: Rect, rect: Rect, mask: CropMask) {
        if !rect.is_positive() {
            return;
        }
        let painter = ui.painter().with_clip_rect(image);
        let dark = ui.visuals().dark_mode;
        let size =
            [rect.width().ceil() as u32, rect.height().ceil() as u32].map(|x| x.clamp(1, 1024));
        if self
            .cutout
            .as_ref()
            .is_none_or(|p| p.size != size || p.dark != dark || p.mask != mask)
        {
            let pixels = mask
                .coverage(size)
                .into_iter()
                .enumerate()
                .map(|(i, alpha)| {
                    let width = size[0] as usize;
                    let even = ((i % width) / 8 + (i / width) / 8).is_multiple_of(2);
                    let shade = if dark {
                        if even { 46 } else { 65 }
                    } else if even {
                        215
                    } else {
                        239
                    };
                    Color32::from_rgba_unmultiplied(shade, shade, shade, 255 - alpha)
                })
                .collect();
            let texture = egui::ColorImage::new(size.map(|d| d as usize), pixels);
            self.cutout = Some(Preview {
                mask,
                size,
                dark,
                texture: ui.ctx().load_texture(
                    "crop-cutout",
                    texture,
                    egui::TextureOptions::LINEAR,
                ),
            });
        }
        shade_exterior(&painter, image, rect);
        painter.image(
            self.cutout.as_ref().unwrap().texture.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
    }

    pub(super) fn draw_cutout(&mut self, ui: &egui::Ui, image: Rect, rect: Rect) {
        self.draw_mask(ui, image, rect, CropMask::single(self.crop_shape.clone()));
        let painter = ui.painter().with_clip_rect(image);
        self.crop_shape.outline(
            &painter,
            rect,
            Stroke::new(3_f32, Color32::from_black_alpha(180)),
        );
        self.crop_shape
            .outline(&painter, rect, Stroke::new(1.25_f32, Color32::WHITE));
        crop_handles(&painter, rect);
    }
}

#[cfg(test)]
#[path = "crop_shape_tests.rs"]
mod tests;
