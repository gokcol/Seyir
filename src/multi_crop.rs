//! The regular Crop editor owns the active selection. Park completed crops
//! either side of it in creation order, independent of the editing order.
use super::*;

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Slot {
    rect: Rect,
    shape: Arc<CropShape>,
    preset: Preset,
}

#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Crops {
    others: Vec<Slot>,
    active: usize,
    separate: bool,
}

impl Crops {
    pub(super) fn valid(&self, bounds: Rect) -> bool {
        self.active <= self.others.len()
            && self.others.iter().all(|s| {
                s.rect.is_positive()
                    && bounds.contains_rect(s.rect)
                    && crop_shape::valid(&s.shape, Some(s.rect), s.preset)
            })
    }

    fn index(&self, parked: usize) -> usize {
        parked + usize::from(parked >= self.active)
    }
}

pub(crate) struct CropSet {
    pub(crate) bounds: CropAction,
    pub(crate) parts: Vec<([u32; 4], Arc<CropShape>)>,
}

// Relative to the combined output, so Copy Edits can replay at another size.
#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CropMask(Arc<[(Rect, Arc<CropShape>)]>);

impl CropSet {
    pub(crate) fn mask(&self) -> CropMask {
        let CropAction::Apply {
            x,
            y,
            width,
            height,
        } = self.bounds
        else {
            unreachable!()
        };
        let size = vec2(width as f32, height as f32);
        CropMask(
            self.parts
                .iter()
                .map(|([left, top, w, h], shape)| {
                    let min = vec2((left - x) as f32, (top - y) as f32);
                    let max = min + vec2(*w as f32, *h as f32);
                    (
                        Rect::from_min_max((min / size).to_pos2(), (max / size).to_pos2()),
                        shape.clone(),
                    )
                })
                .collect(),
        )
    }
}

impl CropMask {
    pub(crate) fn valid(&self) -> bool {
        let unit = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        !self.0.is_empty()
            && self.0.len() <= 4096
            && self.0.iter().all(|(rect, shape)| {
                rect.is_positive()
                    && unit.contains_rect(*rect)
                    && crop_shape::valid(shape, Some(*rect), Preset::Free)
            })
    }
    pub(crate) fn reopen(&self, [x, y, r, b]: [f64; 4]) -> CropSelection {
        let mut editor = CropSelection::new(0.);
        let outer = Rect::from_min_max(pos2(x as f32, y as f32), pos2(r as f32, b as f32));
        let point = |p: Pos2| outer.min + p.to_vec2() * outer.size();
        editor.multi.others = self
            .0
            .iter()
            .map(|(rect, shape)| Slot {
                rect: Rect::from_min_max(point(rect.min), point(rect.max)),
                shape: shape.clone(),
                preset: Preset::Free,
            })
            .collect();
        editor.take_crop(0);
        editor
    }
    pub(crate) fn single(shape: Arc<CropShape>) -> Self {
        Self(Arc::new([(
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            shape,
        )]))
    }

    // Union the coverage, never composite the same photo over itself. Even
    // completely overlapping shapes must leave translucent pixels unchanged.
    pub(super) fn coverage(&self, size: [u32; 2]) -> Vec<u8> {
        let mut alpha = vec![0; size[0] as usize * size[1] as usize];
        for (rect, shape) in self.0.iter() {
            if let Some(CropAction::Apply {
                x,
                y,
                width,
                height,
            }) = pixel_bounds(*rect, size)
            {
                shape.merge_crop_coverage(&mut alpha, size, [x, y, width, height]);
            }
        }
        alpha
    }

    pub(crate) fn cut_out(&self, image: &mut image::RgbaImage) {
        match self.0.as_ref() {
            [] => (),
            [(_, shape)] => shape.cut_out(image),
            _ => {
                let mask = self.coverage([image.width(), image.height()]);
                for (p, alpha) in image.pixels_mut().zip(mask) {
                    p[3] = ((u16::from(p[3]) * u16::from(alpha) + 127) / 255) as u8;
                    if p[3] == 0 {
                        p.0 = [0; 4];
                    }
                }
            }
        }
    }
}

impl CropSelection {
    pub(crate) fn multiple(&self) -> bool {
        !self.multi.others.is_empty()
    }

    pub(crate) fn separate_crops(&self) -> bool {
        self.multiple() && self.multi.separate
    }

    pub(super) fn has_shaped_crop(&self) -> bool {
        *self.crop_shape != CropShape::Rectangle
            || self
                .multi
                .others
                .iter()
                .any(|s| *s.shape != CropShape::Rectangle)
    }

    fn active_crop(&self, size: [u32; 2]) -> Option<Slot> {
        if !self.path.is_empty() || self.drag.is_some() {
            return None;
        }
        let rect = self.current_selection(&self.frame(size))?;
        rect.is_positive().then(|| Slot {
            rect: self.selection.unwrap_or(rect),
            shape: self.crop_shape.clone(),
            preset: self.preset,
        })
    }

    fn resolved(&self, slot: &Slot, size: [u32; 2]) -> Option<Rect> {
        let frame = self.frame_for(size, slot.preset);
        if !frame.limit.is_positive() {
            return None;
        }
        Self::snap_crop(&frame, frame.fitted(slot.rect), slot.preset)
    }

    pub(crate) fn crop_set(&self, size: [u32; 2]) -> Option<CropSet> {
        if !self.path.is_empty() {
            return None;
        }
        let frame = self.frame(size);
        let mut parts = Vec::with_capacity(self.multi.others.len() + 1);
        let mut left = frame.size[0];
        let mut top = frame.size[1];
        let mut right = 0;
        let mut bottom = 0;
        for index in 0..=self.multi.others.len() {
            let (rect, shape) = if index == self.multi.active {
                (self.current_selection(&frame)?, self.crop_shape.clone())
            } else {
                let s = &self.multi.others[index - usize::from(index > self.multi.active)];
                (self.resolved(s, size)?, s.shape.clone())
            };
            let CropAction::Apply {
                x,
                y,
                width,
                height,
            } = pixel_bounds(rect, frame.size)?
            else {
                return None;
            };
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + width);
            bottom = bottom.max(y + height);
            parts.push(([x, y, width, height], shape));
        }
        Some(CropSet {
            parts,
            bounds: CropAction::Apply {
                x: left,
                y: top,
                width: right - left,
                height: bottom - top,
            },
        })
    }

    fn clear_active(&mut self) {
        self.selection = None;
        self.preset = Preset::Free;
        self.drag = None;
        self.horizon = false;
        self.path.clear();
        self.last_polygon_click = None;
        self.cutout = None;
    }

    pub(super) fn reset_crop(&mut self) {
        if self.multiple() {
            self.clear_active();
            self.crop_shape = Default::default();
        } else {
            *self = Self::new(self.initial_angle);
        }
    }

    fn add_crop(&mut self, slot: Slot) {
        self.multi.others.insert(self.multi.active, slot);
        self.multi.active = self.multi.others.len();
        self.clear_active();
        // Keep the drawing tool for repeated cutouts, never its old vertices.
        self.crop_shape = Arc::new(match *self.crop_shape {
            CropShape::Ellipse => CropShape::Ellipse,
            CropShape::Polygon(_) => CropShape::Polygon(vec![]),
            CropShape::Freehand(_) => CropShape::Freehand(vec![]),
            _ => CropShape::Rectangle,
        });
    }

    fn take_crop(&mut self, index: usize) {
        let slot = self.multi.others.remove(index);
        self.clear_active();
        self.selection = Some(slot.rect);
        self.crop_shape = slot.shape;
        self.preset = slot.preset;
        self.multi.active = index;
        if !self.multiple() {
            self.multi.separate = false;
        }
    }

    fn switch_crop(&mut self, index: usize, size: [u32; 2]) {
        if index == self.multi.active || !self.path.is_empty() {
            return;
        }
        if let Some(slot) = self.active_crop(size) {
            self.multi.others.insert(self.multi.active, slot);
            self.take_crop(index);
        } else {
            // Switching away from a newly added, still empty slot cancels it.
            self.take_crop(index - usize::from(index > self.multi.active));
        }
    }

    pub(super) fn select_crop_at(
        &mut self,
        response: &egui::Response,
        image: Rect,
        size: [u32; 2],
    ) -> bool {
        if !response.clicked_by(egui::PointerButton::Primary)
            || self.horizon
            || !self.path.is_empty()
            || self.active_crop(size).is_none()
        {
            return false;
        }
        let Some(p) = response.interact_pointer_pos() else {
            return false;
        };
        let point = to_image(image, p);
        if self
            .current_selection(&self.frame(size))
            .is_some_and(|r| self.crop_shape.contains(r, point))
        {
            return false;
        }
        if let Some(i) = self.multi.others.iter().rposition(|s| {
            self.resolved(s, size)
                .is_some_and(|r| s.shape.contains(r, point))
        }) {
            self.switch_crop(self.multi.index(i), size);
            return true;
        }
        false
    }

    pub(super) fn add_crop_button(&mut self, ui: &mut egui::Ui, size: [u32; 2]) {
        let slot = self.active_crop(size);
        let add = ActionButton::new(Glyph::Plus, "Add Crop").dashed();
        let compact = ui.available_width() < add.width(ui) + 390.;
        if ui
            .add_enabled(slot.is_some(), add.compact(compact))
            .clicked()
            && let Some(slot) = slot
        {
            self.add_crop(slot);
        }
    }

    pub(super) fn multi_controls(&mut self, ui: &mut egui::Ui, size: [u32; 2]) {
        ui.horizontal(|ui| {
            let count = self.multi.others.len() + 1;
            let mut selected = self.multi.active;
            let compact = ui.available_width() < 410.;
            ui.spacing_mut().interact_size.y = ActionButton::height(ui.ctx());
            ui.add_enabled_ui(self.path.is_empty(), |ui| {
                egui::ComboBox::from_id_salt("crop-number")
                    .width(if compact { 66. } else { 100. })
                    .selected_text(format!("{} / {count}", selected + 1))
                    .show_ui(ui, |ui| {
                        for i in 0..count {
                            let shape = if i == self.multi.active {
                                &self.crop_shape
                            } else {
                                &self.multi.others[i - usize::from(i > self.multi.active)].shape
                            };
                            let name = if matches!(**shape, CropShape::Freehand(_)) {
                                "Lasso"
                            } else {
                                shape.name()
                            };
                            ui.selectable_value(
                                &mut selected,
                                i,
                                format!("{} · {}", i + 1, tr(name)),
                            );
                        }
                    });
            });
            if selected != self.multi.active {
                self.switch_crop(selected, size);
            }
            if !self.multiple() {
                return;
            }
            if ui
                .add(ActionButton::new(Glyph::Trash, "Remove Crop").compact(true))
                .clicked()
            {
                self.take_crop(self.multi.active.min(self.multi.others.len() - 1));
                return;
            }
            ui.separator();
            let options = ["Single image", "Separate images"];
            let room = ui.available_width();
            let separate = &mut self.multi.separate;
            if room > 360. {
                for (i, label) in options.into_iter().enumerate() {
                    ui.selectable_value(separate, i == 1, tr(label));
                }
            } else {
                egui::ComboBox::from_id_salt("crop-output")
                    .width(room)
                    .truncate()
                    .selected_text(tr(options[usize::from(*separate)]))
                    .show_ui(ui, |ui| {
                        for (i, label) in options.into_iter().enumerate() {
                            ui.selectable_value(separate, i == 1, tr(label));
                        }
                    });
            }
        });
    }

    pub(super) fn draw_crops(
        &mut self,
        ui: &egui::Ui,
        image: Rect,
        size: [u32; 2],
        active: Option<Rect>,
    ) {
        let painter = ui.painter().with_clip_rect(image);
        if !self.separate_crops()
            && let Some(set) = self.crop_set(size)
            && let CropAction::Apply {
                x,
                y,
                width,
                height,
            } = set.bounds
        {
            let dims = self.frame(size).size;
            let scale = image.size() / vec2(dims[0] as f32, dims[1] as f32);
            let rect = Rect::from_min_size(
                image.min + vec2(x as f32, y as f32) * scale,
                vec2(width as f32, height as f32) * scale,
            );
            self.draw_mask(ui, image, rect, set.mask());
        }
        let draw = |index: usize, shape: &CropShape, rect: Rect| {
            let selected = index == self.multi.active;
            let color = if selected {
                Color32::WHITE
            } else {
                Color32::from_white_alpha(205)
            };
            shape.outline(
                &painter,
                rect,
                Stroke::new(3., Color32::from_black_alpha(180)),
            );
            shape.outline(
                &painter,
                rect,
                Stroke::new(if selected { 1.6 } else { 1. }, color),
            );
            let center = (rect.min + vec2(14., 14.)).min(rect.center());
            let fill = if selected {
                ui.visuals().selection.stroke.color
            } else {
                Color32::from_black_alpha(185)
            };
            painter.circle(center, 10., fill, (1., color));
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                index + 1,
                egui::FontId::proportional(12.),
                if selected {
                    ui.visuals().panel_fill
                } else {
                    Color32::WHITE
                },
            );
        };
        for (i, slot) in self.multi.others.iter().enumerate() {
            if let Some(rect) = self.resolved(slot, size) {
                draw(self.multi.index(i), &slot.shape, from_image(image, rect));
            }
        }
        if let Some(rect) = active {
            draw(self.multi.active, &self.crop_shape, rect);
            crop_handles(&painter, rect);
        }
    }
}

#[cfg(test)]
impl CropSelection {
    // Coordinates span a 100 × 200 oriented photo in the viewer tests.
    pub(crate) fn test_multi_crop(&mut self) {
        let size = [200, 100];
        let square = |x, y| Rect::from_min_size(pos2(x, y), vec2(0.25, 0.25));
        self.selection = Some(square(0.05, 0.1));
        for (x, y, shape) in [
            (0.65, 0.1, CropShape::Ellipse),
            (
                0.05,
                0.6,
                CropShape::Polygon(vec![pos2(0., 0.), pos2(1., 0.), pos2(1., 1.)]),
            ),
            (
                0.65,
                0.6,
                CropShape::Freehand(vec![pos2(0., 0.), pos2(1., 1.), pos2(0., 1.)]),
            ),
        ] {
            self.add_crop(self.active_crop(size).unwrap());
            self.selection = Some(square(x, y));
            self.crop_shape = Arc::new(shape);
        }
        self.switch_crop(1, size);
    }
}
