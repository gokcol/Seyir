//! The sample stays anchored in the photo. Destinations are local to the
//! selection so the same strokes survive a move, rotation or change of scale.
use super::*;
use egui::{Pos2, Vec2, vec2};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Stroke {
    source: Pos2,
    radius: f32,
    points: Vec<Pos2>,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Stamp {
    pub(super) size: i32,
    source: Option<Pos2>,
    strokes: Vec<Stroke>,
}

impl Default for Stamp {
    fn default() -> Self {
        Self {
            size: 24,
            source: None,
            strokes: vec![],
        }
    }
}

impl Stamp {
    pub(super) fn valid(&self) -> bool {
        let valid =
            |p: Pos2| p.is_finite() && (0.0..=1.).contains(&p.x) && (0.0..=1.).contains(&p.y);
        (3..=100).contains(&self.size)
            && self.source.is_none_or(valid)
            && self.strokes.iter().all(|s| {
                valid(s.source)
                    && (0.003..=0.1).contains(&s.radius)
                    && !s.points.is_empty()
                    && s.points.iter().copied().all(valid)
            })
    }

    pub(super) fn active(&self) -> bool {
        !self.strokes.is_empty()
    }
    pub(super) fn bytes(&self) -> usize {
        self.strokes
            .iter()
            .map(|s| std::mem::size_of::<Stroke>() + std::mem::size_of_val(s.points.as_slice()))
            .sum()
    }
    pub(super) fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        let undo = ui
            .horizontal_wrapped(|ui| {
                if ui
                    .add(
                        ActionButton::new(Glyph::Color, "Set source").toggle(self.source.is_none()),
                    )
                    .clicked()
                {
                    self.source = None;
                }
                ui.add_enabled(self.active(), ActionButton::new(Glyph::Undo, "Undo stroke"))
                    .clicked()
            })
            .inner;
        if undo {
            self.strokes.pop();
        }
        ui.horizontal(|ui| {
            let label = ui.label(tr("Brush size"));
            let width = (ui.available_width() - 64.).max(64.);
            let slider =
                theme::adjustment_slider(ui, egui::Slider::new(&mut self.size, 3..=100), width)
                    .labelled_by(label.id);
            if theme::repeat_click(ui, &slider) {
                self.size = 24;
            }
        });
        ui.weak(tr(
            "Click a source, then paint inside the selection. Alt-click to resample.",
        ));
        undo
    }

    pub(super) fn apply(
        &self,
        image: &mut RgbaImage,
        frame: &Placement,
        mask: &Coverage,
        settings: Settings,
    ) {
        let [x, y, w, h] = frame.bounds;
        let dims = vec2(image.width() as f32, image.height() as f32);
        // Keep the input immutable across overlapping dabs to avoid smearing.
        let mut patch = imageops::crop_imm(image, x, y, w, h).to_image();
        for stroke in &self.strokes {
            let radius = (stroke.radius * dims.min_elem()).max(1.);
            let radius_sq = radius * radius;
            let position = |p: Pos2| frame.project(p.to_vec2());
            let first = position(stroke.points[0]);
            let source = (stroke.source.to_vec2() * dims)
                .min(dims - Vec2::splat(1.))
                .floor();
            let offset = source - first.floor();
            let mut prev = first;
            for &point in &stroke.points {
                let to = position(point);
                let delta = to - prev;
                let len = delta.length_sq();
                let margin = Vec2::splat(radius);
                let min = (prev.min(to) - margin).floor().max(Vec2::ZERO);
                let max = (prev.max(to) + margin).ceil().min(vec2(w as f32, h as f32));
                for j in min.y as u32..max.y as u32 {
                    for i in min.x as u32..max.x as u32 {
                        let d = vec2(i as f32 + 0.5, j as f32 + 0.5) - prev;
                        let along = if len == 0. {
                            0.
                        } else {
                            (d.dot(delta) / len).clamp(0., 1.)
                        };
                        let dist = (d - along * delta).length_sq();
                        if dist >= radius_sq {
                            continue;
                        }
                        let Some(&sample) = image.get_pixel_checked(
                            (i as i32 + offset.x as i32) as u32,
                            (j as i32 + offset.y as i32) as u32,
                        ) else {
                            continue;
                        };
                        let falloff = ((1. - dist.sqrt() / radius) * 4.).clamp(0., 1.);
                        // Neighbouring segments share a source offset. A soft edge
                        // crossing an earlier centre must not erase that centre.
                        let weight = (falloff * 255.).round() as u8;
                        patch[(i, j)] = blend(patch[(i, j)], sample, weight);
                    }
                }
                prev = to;
            }
        }
        // Apply opacity and feather exactly once, even across overlapping strokes.
        for (i, j, p) in patch.enumerate_pixels() {
            let original = &mut image[(x + i, y + j)];
            *original = blend(*original, *p, settings.weight(mask.at(i, j)));
        }
    }
}

impl RegionEffect {
    pub(crate) fn stamp_source(&self) -> Option<Pos2> {
        self.stamp.source
    }
    pub(crate) fn sample_stamp(&mut self, point: Pos2) {
        self.stamp.source = Some(point);
    }
    pub(crate) fn stamp_at(&mut self, local: Pos2, start: bool) {
        let Some(source) = self.stamp.source else {
            return;
        };
        if start {
            self.stamp.strokes.push(Stroke {
                source,
                radius: self.stamp.size as f32 / 1000.,
                points: Vec::new(),
            });
        }
        if let Some(stroke) = self.stamp.strokes.last_mut() {
            let p = local.clamp(Pos2::ZERO, egui::pos2(1., 1.));
            if stroke.points.last() != Some(&p) {
                stroke.points.push(p);
            }
        }
    }
    pub(crate) fn stamping(&self) -> bool {
        self.mode() == Mode::Stamp && !self.settings.disabled
    }
    pub(crate) fn stamp_radius(&self) -> f32 {
        self.stamp.size as f32 / 1000.
    }
}
