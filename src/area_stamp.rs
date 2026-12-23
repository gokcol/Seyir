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
        let sampling = self.source.is_none() || ui.input(|i| i.modifiers.alt);
        let (step, title, hint) = if sampling {
            (
                "1",
                "Choose source",
                "Click the part of the photo you want to copy.",
            )
        } else {
            (
                "2",
                "Paint",
                "Move inside the selection to preview. Click or drag to paint.",
            )
        };
        ui.horizontal(|ui| {
            let (badge, _) = ui.allocate_exact_size(Vec2::splat(21.), egui::Sense::hover());
            let accent = ui.visuals().selection.stroke.color;
            ui.painter()
                .circle_filled(badge.center(), 10., accent.gamma_multiply(0.16));
            ui.painter().text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                step,
                egui::FontId::proportional(13.),
                accent,
            );
            ui.strong(tr(title));
        });
        ui.label(tr(hint));
        let undo = ui
            .horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        self.source.is_some(),
                        ActionButton::new(Glyph::Refresh, "Change source"),
                    )
                    .on_hover_ui(|ui| {
                        let hint = tr("Click a source, then paint inside the selection. Alt-click to resample.");
                        if cfg!(target_os = "macos") {
                            ui.label(hint.replace("Alt", "Option"));
                        } else {
                            ui.label(hint);
                        }
                    })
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
        undo
    }

    pub(super) fn apply(
        &self,
        image: &mut RgbaImage,
        frame: &Placement,
        mask: &Coverage,
        settings: Settings,
    ) {
        let patch = self.patch(image, frame);
        composite_patch(image, &patch, frame, mask, settings);
    }

    fn patch(&self, image: &RgbaImage, frame: &Placement) -> RgbaImage {
        let [x, y, w, h] = frame.bounds;
        // Keep the input immutable across overlapping dabs to avoid smearing.
        let mut patch = imageops::crop_imm(image, x, y, w, h).to_image();
        for stroke in &self.strokes {
            stroke.paint(image, frame, |i, j, sample, weight| {
                patch[(i, j)] = blend(patch[(i, j)], sample, weight);
            });
        }
        patch
    }
}

impl Stroke {
    fn offset(&self, frame: &Placement, dims: Vec2) -> Vec2 {
        let source = (self.source.to_vec2() * dims)
            .min(dims - Vec2::splat(1.))
            .floor();
        source - frame.project(self.points[0].to_vec2()).floor()
    }

    fn paint(
        &self,
        image: &RgbaImage,
        frame: &Placement,
        mut paint: impl FnMut(u32, u32, Rgba<u8>, u8),
    ) {
        let [_, _, w, h] = frame.bounds;
        let dims = vec2(image.width() as f32, image.height() as f32);
        let radius = (self.radius * dims.min_elem()).max(1.);
        let radius_sq = radius * radius;
        let position = |p: Pos2| frame.project(p.to_vec2());
        let first = position(self.points[0]);
        let offset = self.offset(frame, dims);
        let mut prev = first;
        for &point in &self.points {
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
                    paint(i, j, sample, weight);
                }
            }
            prev = to;
        }
    }
}

fn composite_patch(
    image: &mut RgbaImage,
    patch: &RgbaImage,
    frame: &Placement,
    mask: &Coverage,
    settings: Settings,
) {
    let [x, y, _, _] = frame.bounds;
    // Apply opacity and feather exactly once, even across overlapping strokes.
    for (i, j, p) in patch.enumerate_pixels() {
        let original = &mut image[(x + i, y + j)];
        *original = blend(*original, *p, settings.weight(mask.at(i, j)));
    }
}

// Hover reads the same bounded preview as the editor. Reuse the input to
// the stamp step, the feathered mask and previous strokes as the cursor moves.
pub(crate) struct StampPreview {
    input: RgbaImage,
    patch: RgbaImage,
    frame: Placement,
    mask: Coverage,
}

impl StampPreview {
    pub(crate) fn new(effect: &RegionEffect, mut input: RgbaImage, bounds: [u32; 4]) -> Self {
        let frame = Placement::new(bounds, effect.rotation, [input.width(), input.height()]);
        let mask = effect.shape.coverage(&frame).soften(&frame, effect.feather);
        for step in effect
            .steps()
            .take(effect.stack.index)
            .filter(|s| effect.enabled_step(*s))
        {
            effect.apply_step(&mut input, &frame, &mask, step, true);
        }
        let patch = effect.stamp.patch(&input, &frame);
        Self {
            input,
            patch,
            frame,
            mask,
        }
    }

    pub(crate) fn dab(
        &self,
        effect: &RegionEffect,
        local: Pos2,
        later_areas: bool,
        render_later: impl FnOnce(&mut RgbaImage),
    ) -> Vec<(u32, u32, Rgba<u8>)> {
        let mut pixels = Vec::new();
        let Some(source) = effect.stamp_source() else {
            return pixels;
        };
        let stroke = Stroke {
            source,
            radius: effect.stamp_radius(),
            points: vec![local],
        };
        let [x, y, _, _] = self.frame.bounds;
        stroke.paint(&self.input, &self.frame, |i, j, sample, weight| {
            let opacity = effect.settings.weight(self.mask.at(i, j));
            if opacity > 0 && weight > 0 {
                let painted = blend(self.patch[(i, j)], sample, weight);
                let original = self.input[(x + i, y + j)];
                pixels.push((x + i, y + j, blend(original, painted, opacity)));
            }
        });
        // Most hovers only touch the brush footprint. If a later adjustment
        // depends on this area, respect its order just as Apply does.
        let mut after = effect
            .steps()
            .skip(effect.stack.index + 1)
            .filter(|s| effect.enabled_step(*s))
            .peekable();
        if !pixels.is_empty() && (later_areas || after.peek().is_some()) {
            let mut image = self.input.clone();
            composite_patch(
                &mut image,
                &self.patch,
                &self.frame,
                &self.mask,
                effect.settings,
            );
            for &(x, y, pixel) in &pixels {
                image[(x, y)] = pixel;
            }
            for step in after {
                effect.apply_step(&mut image, &self.frame, &self.mask, step, true);
            }
            render_later(&mut image);
            for (x, y, pixel) in &mut pixels {
                *pixel = image[(*x, *y)];
            }
        }
        pixels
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

    // A new stroke always starts at the chosen sample. While dragging, use
    // the same projected points and pixel rounding as the image renderer.
    pub(crate) fn stamp_marker(
        &self,
        bounds: [u32; 4],
        size: [u32; 2],
        dragging: bool,
    ) -> Option<Pos2> {
        if !dragging {
            return self.stamp_source();
        }
        let stroke = self.stamp.strokes.last()?;
        let frame = Placement::new(bounds, self.rotation, size);
        let dims = vec2(size[0] as f32, size[1] as f32);
        let last = frame.project(stroke.points.last()?.to_vec2());
        let pixel = last.floor() + stroke.offset(&frame, dims);
        (pixel.min_elem() >= 0. && pixel.x < dims.x && pixel.y < dims.y)
            .then(|| ((pixel + Vec2::splat(0.5)) / dims).to_pos2())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn picture() -> RgbaImage {
        RgbaImage::from_fn(160, 120, |x, y| {
            Rgba([
                x as u8,
                y as u8,
                (x ^ y) as u8,
                if x < 14 { 97 } else { 255 },
            ])
        })
    }

    #[test]
    fn clone_stamp_dab_matches_paint_with_holes_feather_rotation_and_later_edits() {
        let ctx = egui::Context::default();
        let base = picture();
        let bounds = [24, 20, 112, 80];
        let ring = |a, b| vec![pos2(a, a), pos2(b, a), pos2(b, b), pos2(a, b)];
        for angle in [0., 37., 90.] {
            for stacked in [false, true] {
                let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Stamp).unwrap();
                if stacked {
                    e.quick_tool(&ctx, Mode::Mono);
                    e.add_step(&ctx, Mode::Stamp);
                    e.add_step(&ctx, Mode::Sharpen);
                    e.select_step(&ctx, 1);
                }
                e.shape = Shape::Combined(vec![ring(0., 1.), ring(0.5, 0.8)].into());
                e.rotation = angle;
                e.feather = 14;
                e.stamp.size = 95;
                e.settings.opacity = 68;
                // Existing strokes and the new dab overlap. The input is
                // immutable, and neither opacity nor feather can be applied twice.
                e.sample_stamp(pos2(0.9, 0.4));
                e.stamp_at(pos2(0.45, 0.52), true);
                e.sample_stamp(pos2(0.07, 0.12));
                let before = e.clone();
                let preview = StampPreview::new(&e, base.clone(), bounds);
                let later = RegionEffect::new(&ctx, &base, 0., Mode::Mono).unwrap();
                let paint_later =
                    |image: &mut RgbaImage| later.apply_ordered(image, [55, 25, 40, 75], true);
                for local in [pos2(0.47, 0.55), pos2(0.03, 0.2)] {
                    let tile = preview.dab(&e, local, stacked, |img| {
                        if stacked {
                            paint_later(img)
                        }
                    });
                    assert!(!tile.is_empty());
                    let mut final_effect = e.clone();
                    final_effect.stamp_at(local, true);
                    let mut expected = base.clone();
                    final_effect.apply_ordered(&mut expected, bounds, true);
                    if stacked {
                        paint_later(&mut expected);
                    }
                    for (x, y, pixel) in tile {
                        assert_eq!(pixel, expected[(x, y)], "angle={angle} at ({x}, {y})");
                        if angle == 0. {
                            assert!(!(80..113).contains(&x) || !(60..84).contains(&y));
                        }
                    }
                }
                assert!(e.same_edit(&before));
            }
        }
    }

    #[test]
    fn clone_stamp_crosshair_tracks_sampled_pixels_and_restarts_after_release() {
        let ctx = egui::Context::default();
        let base = picture();
        let mut e = RegionEffect::new(&ctx, &base, 0., Mode::Stamp).unwrap();
        let bounds = [20, 20, 120, 80];
        let size = [160, 120];
        let source = pos2(0.2, 0.25);
        let marker = |effect: &RegionEffect| {
            effect.stamp_marker(bounds, size, true).unwrap().to_vec2() * vec2(160., 120.)
        };
        for angle in [0., 90., -37.] {
            e.rotation = angle;
            e.sample_stamp(source);
            e.stamp_at(pos2(0.5, 0.5), true);
            assert_eq!(marker(&e), vec2(32.5, 30.5));
            let end = pos2(0.65, 0.6);
            e.stamp_at(end, false);
            let pixel = marker(&e);
            let frame = Placement::new(bounds, angle, size);
            let dest = frame.project(end.to_vec2()).floor();
            let mut image = base.clone();
            e.apply_ordered(&mut image, bounds, true);
            assert_eq!(
                image[(
                    frame.bounds[0] + dest.x as u32,
                    frame.bounds[1] + dest.y as u32
                )],
                base[(pixel.x as u32, pixel.y as u32)]
            );
            assert_ne!(pixel, vec2(32.5, 30.5));
            assert_eq!(e.stamp_marker(bounds, size, false), Some(source));
        }
        e.rotation = 0.;
        e.sample_stamp(pos2(0.99, 0.5));
        e.stamp_at(pos2(0.5, 0.5), true);
        e.stamp_at(pos2(0.8, 0.5), false);
        assert!(e.stamp_marker(bounds, size, true).is_none());
    }
}
